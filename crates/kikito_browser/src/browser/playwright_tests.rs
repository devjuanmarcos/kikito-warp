use std::time::Instant;

use tungstenite::Message;
use tungstenite::client::IntoClientRequest;

use super::*;

/// A script connected to a relay, with the events it received.
struct Script {
    commands: Arc<Commands>,
    events: Arc<Mutex<Vec<Value>>>,
}

impl Script {
    fn connect(address: &str) -> Self {
        let (mut incoming, outgoing) = wire::dial(address).unwrap();
        let commands = Arc::new(Commands::new(outgoing, 1));
        let events: Arc<Mutex<Vec<Value>>> = Arc::default();
        let (reader, log) = (commands.clone(), events.clone());
        thread::spawn(move || {
            while let Some(text) = incoming.next() {
                let message: Value = serde_json::from_str(&text).unwrap();
                if message["method"].is_string() {
                    log.lock().unwrap().push(message);
                } else {
                    reader.settle(&message);
                }
            }
            reader.end();
        });
        Self { commands, events }
    }

    fn ask(&self, method: &str, params: Value, session: Option<&str>) -> Result<Value, String> {
        self.commands
            .ask(method, params, session, Duration::from_secs(20))
    }

    fn session_of(&self, target: &str) -> Option<String> {
        let events = self.events.lock().unwrap();
        events
            .iter()
            .filter(|event| event["method"] == "Target.attachedToTarget")
            .map(|event| &event["params"])
            .find(|params| params["targetInfo"]["targetId"] == target)
            .and_then(|params| params["sessionId"].as_str().map(str::to_owned))
    }
}

struct FakeTabs {
    address: String,
    own: Mutex<Vec<String>>,
    closed: Mutex<Vec<String>>,
}

impl Tabs for FakeTabs {
    fn own(&self) -> Vec<String> {
        self.own.lock().unwrap().clone()
    }

    fn wake(&self) -> Vec<String> {
        self.own()
    }

    fn open(&self, _url: &str) -> Result<String, String> {
        self.own.lock().unwrap().push("new".to_owned());
        Ok("new".to_owned())
    }

    fn close(&self, target: &str) -> Result<(), String> {
        self.closed.lock().unwrap().push(target.to_owned());
        Ok(())
    }

    fn is_mine(&self, _target: &str) -> bool {
        false
    }

    fn browser_address(&self) -> Result<String, String> {
        Ok(self.address.clone())
    }
}

/// A browser with the agent's page, the user's, and cookies of both.
fn fake_browser() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://{}/devtools/browser/x", listener.local_addr().unwrap());
    let received: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = received.clone();
    let page =
        |id: &str| json!({ "targetId": id, "type": "page", "url": format!("https://{id}.dev/") });
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = log.clone();
            thread::spawn(move || {
                let mut socket = tungstenite::accept(stream).unwrap();
                while let Ok(Message::Text(text)) = socket.read() {
                    let command: Value = serde_json::from_str(text.as_str()).unwrap();
                    let method = command["method"].as_str().unwrap().to_owned();
                    log.lock().unwrap().push(method.clone());
                    let result = match method.as_str() {
                        "Target.attachToTarget" => {
                            let target = command["params"]["targetId"].as_str().unwrap();
                            let session = format!("session-{target}");
                            let event = json!({
                                "method": "Target.attachedToTarget",
                                "params": { "sessionId": session, "targetInfo": page(target) },
                            });
                            socket.send(Message::text(event.to_string())).unwrap();
                            json!({ "sessionId": session })
                        }
                        "Target.getTargets" => {
                            json!({ "targetInfos": [page("mine"), page("user")] })
                        }
                        "Storage.getCookies" => json!({ "cookies": [
                            { "name": "a", "domain": "mine.dev" },
                            { "name": "b", "domain": ".user.dev" },
                            { "name": "c", "domain": "e.dev" },
                        ]}),
                        _ => json!({}),
                    };
                    let mut reply = json!({ "id": command["id"], "result": result });
                    if command["sessionId"].is_string() {
                        reply["sessionId"] = command["sessionId"].clone();
                    }
                    if socket.send(Message::text(reply.to_string())).is_err() {
                        break;
                    }
                }
            });
        }
    });
    (address, received)
}

fn fake_relay() -> (String, Arc<FakeTabs>, Arc<Mutex<Vec<String>>>) {
    let (address, received) = fake_browser();
    let tabs = Arc::new(FakeTabs {
        address,
        own: Mutex::new(vec!["mine".to_owned()]),
        closed: Mutex::default(),
    });
    (serve(tabs.clone()).unwrap(), tabs, received)
}

#[test]
fn a_script_sees_only_the_tabs_of_its_agent() {
    let (address, tabs, received) = fake_relay();
    let script = Script::connect(&address);
    let follow = json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
    script.ask("Target.setAutoAttach", follow, None).unwrap();
    // The page is announced before the answer, as Playwright expects.
    assert!(script.session_of("mine").is_some());
    assert!(script.session_of("user").is_none());

    let opened = script
        .ask("Target.createTarget", json!({ "url": "about:blank" }), None)
        .unwrap();
    assert_eq!(opened["targetId"], "new");
    assert!(script.session_of("new").is_some());

    let listed = script.ask("Target.getTargets", json!({}), None).unwrap();
    assert_eq!(listed["targetInfos"].as_array().unwrap().len(), 1);
    let cookies = script.ask("Storage.getCookies", json!({}), None).unwrap();
    assert_eq!(
        cookies["cookies"],
        json!([{ "name": "a", "domain": "mine.dev" }])
    );

    for (method, params) in [
        ("Browser.close", json!({})),
        ("Target.createBrowserContext", json!({})),
        ("Target.closeTarget", json!({ "targetId": "user" })),
        ("Target.attachToTarget", json!({ "targetId": "user" })),
        ("Storage.clearCookies", json!({})),
    ] {
        script.ask(method, params, None).unwrap_err();
        assert!(
            !received.lock().unwrap().contains(&method.to_owned())
                || method == "Target.attachToTarget"
        );
    }
    assert!(tabs.closed.lock().unwrap().is_empty());

    let session = script.session_of("mine");
    script
        .ask("Runtime.evaluate", json!({}), session.as_deref())
        .unwrap();
    script
        .ask("Page.close", json!({}), session.as_deref())
        .unwrap();
    assert_eq!(*tabs.closed.lock().unwrap(), ["mine"]);
    assert!(!received.lock().unwrap().contains(&"Page.close".to_owned()));
}

#[test]
fn only_who_has_the_address_gets_in() {
    let (address, _tabs, _received) = fake_relay();
    let (base, _) = address.rsplit_once('/').unwrap();
    assert!(wire::dial(&format!("{base}/outro")).is_err());

    let mut request = address.as_str().into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", "https://site.dev".parse().unwrap());
    assert!(tungstenite::connect(request).is_err());
    assert!(tungstenite::connect(address.as_str()).is_ok());
}

fn verdict(method: &str, params: Value, page: Option<&str>) -> Verdict {
    let own = HashSet::from(["mine".to_owned()]);
    let hosts = HashSet::from(["app.mine.dev".to_owned()]);
    judge(
        method,
        &params,
        &Reach {
            own: &own,
            hosts: &hosts,
            to_browser: page.is_none(),
            page,
        },
    )
}

#[test]
fn cookies_are_written_only_on_own_sites() {
    let set = |cookie: Value| verdict("Storage.setCookies", json!({ "cookies": [cookie] }), None);
    for cookie in [
        json!({ "domain": "app.mine.dev" }),
        json!({ "domain": ".mine.dev" }),
        json!({ "url": "https://app.mine.dev/x" }),
        json!({ "url": "http://localhost:3000/" }),
    ] {
        assert_eq!(set(cookie.clone()), Verdict::Forward, "{cookie}");
    }
    for cookie in [
        json!({ "domain": "other.mine.dev" }),
        json!({ "domain": "ine.dev" }),
        json!({ "url": "https://bank.dev/" }),
        json!({}),
    ] {
        assert!(
            matches!(set(cookie.clone()), Verdict::Refuse(_)),
            "{cookie}"
        );
    }
}

#[test]
fn commands_to_the_whole_browser_are_refused_by_default() {
    for method in [
        "Fetch.enable",
        "Tracing.start",
        "Browser.crash",
        "Target.exposeDevToolsProtocol",
    ] {
        assert!(
            matches!(verdict(method, json!({}), None), Verdict::Refuse(_)),
            "{method}"
        );
    }
    for method in ["Fetch.enable", "Page.navigate", "Target.setAutoAttach"] {
        assert_eq!(
            verdict(method, json!({}), Some("mine")),
            Verdict::Forward,
            "{method}"
        );
    }
    assert!(matches!(
        verdict("Browser.crash", json!({}), Some("mine")),
        Verdict::Refuse(_)
    ));
    assert!(matches!(
        verdict("Page.close", json!({}), Some("user")),
        Verdict::Refuse(_)
    ));
    assert_eq!(
        verdict("Page.bringToFront", json!({}), Some("mine")),
        Verdict::Answer(json!({}))
    );
}

/// A browser that only has an address from the third time it is asked.
struct LateTabs {
    address: String,
    asked: Mutex<u32>,
}

impl Tabs for LateTabs {
    fn own(&self) -> Vec<String> {
        Vec::new()
    }

    fn wake(&self) -> Vec<String> {
        Vec::new()
    }

    fn open(&self, _url: &str) -> Result<String, String> {
        Err("sem abas".to_owned())
    }

    fn close(&self, _target: &str) -> Result<(), String> {
        Err("sem abas".to_owned())
    }

    fn is_mine(&self, _target: &str) -> bool {
        false
    }

    fn browser_address(&self) -> Result<String, String> {
        let mut asked = self.asked.lock().unwrap();
        *asked += 1;
        if *asked < 3 {
            return Err("ainda abrindo".to_owned());
        }
        Ok(self.address.clone())
    }
}

#[test]
fn a_browser_that_is_still_starting_gets_another_chance() {
    let (address, _) = fake_browser();
    let tabs = Arc::new(LateTabs {
        address,
        asked: Mutex::default(),
    });
    let script = Script::connect(&serve(tabs).unwrap());
    assert!(script.ask("Browser.getVersion", json!({}), None).is_ok());
}

/// Tabs of a browser started for the test.
struct RealTabs {
    endpoint: String,
    own: Mutex<Vec<String>>,
}

impl Tabs for RealTabs {
    fn own(&self) -> Vec<String> {
        self.own.lock().unwrap().clone()
    }

    fn wake(&self) -> Vec<String> {
        self.own()
    }

    fn open(&self, url: &str) -> Result<String, String> {
        let target = crate::browser::real_tests::new_tab(&self.endpoint, url);
        self.own.lock().unwrap().push(target.clone());
        Ok(target)
    }

    fn close(&self, target: &str) -> Result<(), String> {
        close_page(&json!({ "endpoint": self.endpoint, "target_id": target })).map(|_| ())
    }

    fn is_mine(&self, _target: &str) -> bool {
        false
    }

    fn browser_address(&self) -> Result<String, String> {
        browser_address(&self.endpoint)
    }
}

#[test]
fn many_tabs_of_a_real_browser_work_at_once() {
    use crate::browser::real_tests::{RealBrowser, site};
    let Some(browser) = RealBrowser::start() else {
        return;
    };
    let tabs = Arc::new(RealTabs {
        endpoint: browser.endpoint.clone(),
        own: Mutex::default(),
    });
    let script = Script::connect(&serve(tabs).unwrap());
    let product = script.ask("Browser.getVersion", json!({}), None).unwrap();
    assert!(product["product"].is_string());
    let follow = json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
    script.ask("Target.setAutoAttach", follow, None).unwrap();
    script.ask("Target.getTargetInfo", json!({}), None).unwrap();
    let site = site();
    const TABS: usize = 12;
    let started = Instant::now();
    thread::scope(|scope| {
        for index in 0..TABS {
            let (script, site) = (&script, &site);
            scope.spawn(move || {
                let tab = script
                    .ask("Target.createTarget", json!({ "url": "about:blank" }), None)
                    .unwrap();
                let target = tab["targetId"].as_str().unwrap();
                let session = script.session_of(target).unwrap();
                let ask = |method, params| script.ask(method, params, Some(&session)).unwrap();
                ask("Page.enable", json!({}));
                ask(
                    "Page.navigate",
                    json!({ "url": format!("{site}/?aba={index}") }),
                );
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    let page = ask(
                        "Runtime.evaluate",
                        json!({ "expression": "document.readyState + location.search" }),
                    );
                    if page["result"]["value"] == format!("complete?aba={index}") {
                        break;
                    }
                    assert!(Instant::now() < deadline, "{page}");
                    thread::sleep(Duration::from_millis(10));
                }
                script
                    .ask("Target.closeTarget", json!({ "targetId": target }), None)
                    .unwrap();
            });
        }
    });
    println!(
        "{TABS} tabs opened, loaded and closed in {:?}",
        started.elapsed()
    );
    // The browser's first tab is not of the agent.
    let left = script.ask("Target.getTargets", json!({}), None).unwrap();
    assert_eq!(left["targetInfos"], json!([]));
    assert!(!browser.pages().is_empty());
}
