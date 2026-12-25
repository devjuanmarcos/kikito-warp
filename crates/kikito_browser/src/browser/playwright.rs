//! An address of Kikito's browser where a Playwright script sees only this agent's tabs.
//!
//! The browser is the user's: its own address shows every tab and every sign-in, and closing it
//! closes everybody's work. This one stands between the script and the browser and answers, refuses
//! or narrows the commands that reach past the agent's pages.

use std::collections::{HashMap, HashSet};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};
use uuid::Uuid;

use super::wire::{self, Commands, Link, Outgoing};
use super::{
    COMMAND_TIMEOUT, LOCAL_FILE, close_page, get_json, is_external, is_local_file, live_pages,
    pages, pretty, resolve_endpoint, watch,
};
use crate::tools::ToolResult;

/// Ids of the commands sent on the relay's own account. The client counts from 1, and Chromium
/// takes only 32-bit ids.
const FIRST_OWN_ID: u64 = 1_500_000_000;
/// Kikito stops a page nobody asks about for a few minutes.
const DIAL_ATTEMPTS: u32 = 3;
const DIAL_PAUSE: Duration = Duration::from_millis(500);
const KEEP_AWAKE: Duration = Duration::from_secs(30);

/// Where the agent's tabs come from.
trait Tabs: Send + Sync {
    fn own(&self) -> Vec<String>;
    /// Keeps the agent's pages running and returns their ids.
    fn wake(&self) -> Vec<String>;
    fn open(&self, url: &str) -> Result<String, String>;
    fn close(&self, target: &str) -> Result<(), String>;
    /// Whether a page that has just appeared is the agent's.
    fn is_mine(&self, target: &str) -> bool;
    fn browser_address(&self) -> Result<String, String>;
}

struct KikitoTabs;

fn browser_address(endpoint: &str) -> Result<String, String> {
    get_json(&format!("{endpoint}/json/version"))?["webSocketDebuggerUrl"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "o navegador não informou o endereço dele".to_owned())
}

impl Tabs for KikitoTabs {
    fn own(&self) -> Vec<String> {
        pages::opened()
    }

    fn wake(&self) -> Vec<String> {
        let Ok((_, live)) = live_pages(&json!({})) else {
            return Vec::new();
        };
        pages::opened()
            .into_iter()
            .filter_map(|target| {
                let page = live.iter().find(|page| page.id == target);
                if let Some(page) = page {
                    watch::watch(page);
                }
                let target =
                    page.map_or_else(|| pages::revive(&target), |_| Some(target.clone()))?;
                pages::claim(&target).ok()?;
                Some(target)
            })
            .collect()
    }

    fn open(&self, url: &str) -> Result<String, String> {
        if is_local_file(url) {
            return Err(LOCAL_FILE.to_owned());
        }
        let target = pages::open(url, &Value::Null)?;
        if let Ok((_, live)) = live_pages(&json!({}))
            && let Some(page) = live.iter().find(|page| page.id == target)
        {
            watch::watch(page);
        }
        Ok(target)
    }

    fn close(&self, target: &str) -> Result<(), String> {
        close_page(&json!({ "target_id": target })).map(|_| ())
    }

    fn is_mine(&self, target: &str) -> bool {
        pages::is_mine(target)
    }

    fn browser_address(&self) -> Result<String, String> {
        browser_address(&resolve_endpoint(&json!({}))?)
    }
}

pub(crate) fn playwright(arguments: &Value) -> ToolResult {
    let endpoint = resolve_endpoint(arguments)?;
    if is_external(arguments) {
        return pretty(&json!({ "endpoint": endpoint }));
    }
    static ADDRESS: Mutex<Option<String>> = Mutex::new(None);
    let mut address = ADDRESS.lock().unwrap_or_else(PoisonError::into_inner);
    let address = match address.as_ref() {
        Some(address) => address.clone(),
        None => address.insert(serve(Arc::new(KikitoTabs))?).clone(),
    };
    pretty(&json!({
        "endpoint": address,
        "example": format!(
            "const {{ chromium }} = require('playwright');\n\
             const browser = await chromium.connectOverCDP('{address}');\n\
             const context = browser.contexts()[0];\n\
             const pages = await Promise.all(['/', '/login'].map(async path => {{\n  \
             const page = await context.newPage();\n  \
             await page.goto('http://localhost:3000' + path);\n  \
             return page;\n\
             }}));\n\
             // …\n\
             await Promise.all(pages.map(page => page.close()));\n\
             await browser.close(); // só desconecta"
        ),
        "note": "Só as suas abas aparecem, e as novas abrem em segundo plano. Use sempre \
                 browser.contexts()[0]: newContext() não existe aqui. O endereço vale enquanto \
                 esta sessão durar e dá controle das suas abas: não o publique.",
    }))
}

/// Starts to answer scripts, and returns the address for them.
fn serve(tabs: Arc<dyn Tabs>) -> Result<String, String> {
    let failed = |error: std::io::Error| format!("não foi possível abrir o endereço: {error}");
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
    let port = listener.local_addr().map_err(failed)?.port();
    let path = format!("/{}", Uuid::new_v4().simple());
    let address = format!("ws://127.0.0.1:{port}{path}");
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (path, tabs) = (path.clone(), tabs.clone());
            // A client that gives up or has the wrong address is no concern of the others.
            thread::spawn(move || {
                let _ = relay(stream, &path, tabs);
            });
        }
    });
    Ok(address)
}

/// A browser that has just started on a busy machine may miss the first attempts. Trying again is
/// safe because no command was sent yet.
fn dial_browser(tabs: &dyn Tabs) -> Result<(wire::Incoming, wire::Outgoing), String> {
    let mut attempt = 1;
    loop {
        let dialed = tabs
            .browser_address()
            .and_then(|address| wire::dial(&address));
        if dialed.is_ok() || attempt == DIAL_ATTEMPTS {
            return dialed;
        }
        attempt += 1;
        thread::sleep(DIAL_PAUSE);
    }
}

/// Carries one client's conversation with the browser until either side leaves.
fn relay(stream: TcpStream, path: &str, tabs: Arc<dyn Tabs>) -> Result<(), String> {
    let (mut from_client, client, _) = wire::welcome(stream, |asked| asked == path)?;
    let (mut from_browser, browser) = match dial_browser(tabs.as_ref()) {
        Ok(dialed) => dialed,
        Err(error) => {
            client.hang_up();
            return Err(error);
        }
    };
    let relay = Arc::new(Relay {
        tabs,
        client,
        browser: Commands::new(browser, FIRST_OWN_ID),
        state: Mutex::default(),
        attaching: Mutex::default(),
    });
    let reader = relay.clone();
    thread::spawn(move || {
        while let Some(message) = from_browser.next() {
            reader.take_event(message);
        }
        reader.end();
    });
    let (connected, disconnected) = channel::<()>();
    let waker = relay.clone();
    thread::spawn(move || {
        while disconnected.recv_timeout(KEEP_AWAKE) == Err(RecvTimeoutError::Timeout) {
            waker.tabs.wake();
        }
    });
    // How the tabs opened by the agent's pages are found.
    let _ = relay.browser.send(
        "Target.setDiscoverTargets",
        json!({ "discover": true }),
        None,
        channel().0,
    );
    while let Some(message) = from_client.next() {
        relay.take_command(message);
    }
    relay.end();
    drop(connected);
    Ok(())
}

#[derive(Default)]
struct State {
    /// The client wants every page of the agent, present and future.
    follows: bool,
    /// Pages announced to the client.
    attached: HashSet<String>,
    /// Pages the agent's pages opened.
    adopted: HashSet<String>,
    /// The page of each session.
    sessions: HashMap<String, String>,
    /// Sessions that speak to the browser, as the connection itself does.
    browser_sessions: HashSet<String>,
    /// Hosts the agent's pages have been to.
    hosts: HashSet<String>,
}

struct Relay {
    tabs: Arc<dyn Tabs>,
    client: Outgoing,
    browser: Commands,
    state: Mutex<State>,
    /// Held while a page is announced, so that it is announced once and before it is used.
    attaching: Mutex<()>,
}

/// What to do with a command of the client.
#[derive(Debug, PartialEq)]
enum Verdict {
    Forward,
    Answer(Value),
    Refuse(String),
    Do(Task),
}

/// Commands the relay carries out itself.
#[derive(Debug, PartialEq)]
enum Task {
    FollowPages,
    OpenTab,
    CloseTab(String),
    ListOwnPages,
    ReadOwnCookies,
    JoinBrowser,
}

/// The pages and sites a client may reach, and the page a command was sent to, if any.
struct Reach<'a> {
    own: &'a HashSet<String>,
    hosts: &'a HashSet<String>,
    to_browser: bool,
    page: Option<&'a str>,
}

impl Reach<'_> {
    fn has_site(&self, domain: &str) -> bool {
        let domain = domain.trim_start_matches('.').to_lowercase();
        !domain.is_empty()
            && self.hosts.iter().any(|host| {
                *host == domain
                    || host
                        .strip_suffix(&domain)
                        .is_some_and(|rest| rest.ends_with('.'))
            })
    }

    /// Whether the client may write a cookie. A site of this machine is under development, so its
    /// cookies may be set before it is open.
    fn may_set(&self, cookie: &Value) -> bool {
        let host = match cookie["domain"].as_str() {
            Some(domain) => Some(domain.to_owned()),
            None => cookie["url"].as_str().and_then(host_of),
        };
        host.is_some_and(|host| {
            self.has_site(&host)
                || matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]")
                || host.ends_with(".localhost")
        })
    }
}

fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_lowercase)
}

/// Decides what to do with `method`. What reaches the browser as a whole is refused unless listed.
fn judge(method: &str, params: &Value, reach: &Reach<'_>) -> Verdict {
    let refuse = |reason: &str| Verdict::Refuse(format!("{method}: {reason}"));
    let foreign = params["targetId"]
        .as_str()
        .is_some_and(|target| !reach.own.contains(target));
    let own_origin = || {
        params["origin"]
            .as_str()
            .and_then(host_of)
            .is_some_and(|host| reach.has_site(&host))
    };
    match method {
        "Target.closeTarget"
        | "Target.attachToTarget"
        | "Target.getTargetInfo"
        | "Browser.getWindowForTarget"
            if foreign =>
        {
            refuse("essa aba não é sua")
        }
        "Target.attachToTarget"
        | "Target.detachFromTarget"
        | "Target.getTargetInfo"
        | "Browser.getWindowForTarget"
        | "Browser.getWindowBounds"
        | "Browser.getVersion"
        | "SystemInfo.getInfo"
        | "IO.read"
        | "IO.close" => Verdict::Forward,
        "Target.setAutoAttach" if reach.to_browser => {
            if params["autoAttach"] == true {
                Verdict::Do(Task::FollowPages)
            } else {
                Verdict::Answer(json!({}))
            }
        }
        "Target.setAutoAttach" => Verdict::Forward,
        "Target.createTarget" => Verdict::Do(Task::OpenTab),
        "Target.getTargets" => Verdict::Do(Task::ListOwnPages),
        "Target.attachToBrowserTarget" => Verdict::Do(Task::JoinBrowser),
        "Target.getBrowserContexts" => Verdict::Answer(json!({ "browserContextIds": [] })),
        "Target.closeTarget" => match params["targetId"].as_str() {
            Some(target) => Verdict::Do(Task::CloseTab(target.to_owned())),
            None => refuse("falta targetId"),
        },
        "Page.close" => match reach.page.filter(|page| reach.own.contains(*page)) {
            Some(page) => Verdict::Do(Task::CloseTab(page.to_owned())),
            None => refuse("essa aba não é sua"),
        },
        // They would change what the user sees, or how the browser treats the user's own tabs.
        "Target.setDiscoverTargets"
        | "Target.activateTarget"
        | "Page.bringToFront"
        | "Page.setDownloadBehavior"
        | "Browser.setDownloadBehavior"
        | "Browser.setWindowBounds"
        | "Browser.resetPermissions" => Verdict::Answer(json!({})),
        "Browser.grantPermissions" | "Browser.setPermission" => {
            if own_origin() {
                Verdict::Forward
            } else {
                refuse("informe a origem, de um site aberto nas suas abas")
            }
        }
        "Browser.close" => refuse(
            "o navegador é o do usuário e de outros agentes. Feche só as suas abas, com \
             page.close(), e desconecte.",
        ),
        "Target.createBrowserContext" | "Target.disposeBrowserContext" => refuse(
            "este navegador tem um contexto só. Use browser.contexts()[0] no lugar de \
             browser.newContext().",
        ),
        "Storage.getCookies" | "Network.getCookies" | "Network.getAllCookies" => {
            Verdict::Do(Task::ReadOwnCookies)
        }
        "Storage.setCookies"
        | "Network.setCookies"
        | "Network.setCookie"
        | "Network.deleteCookies" => {
            let allowed = match params["cookies"].as_array() {
                Some(cookies) => cookies.iter().all(|cookie| reach.may_set(cookie)),
                None => reach.may_set(params),
            };
            if allowed {
                Verdict::Forward
            } else {
                refuse("só cookies de sites abertos nas suas abas. Navegue até o site antes.")
            }
        }
        "Storage.clearCookies" | "Network.clearBrowserCookies" | "Network.clearBrowserCache" => {
            refuse("apagaria os logins do usuário em todos os sites")
        }
        _ if method.starts_with("Storage.") && own_origin() => Verdict::Forward,
        _ if reach.to_browser
            || ["Browser.", "Target.", "Storage."]
                .iter()
                .any(|domain| method.starts_with(domain)) =>
        {
            refuse("não é aceito aqui, porque alcança o navegador inteiro")
        }
        _ => Verdict::Forward,
    }
}

impl Relay {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn own(&self) -> HashSet<String> {
        let mut own: HashSet<String> = self.tabs.own().into_iter().collect();
        own.extend(self.state().adopted.iter().cloned());
        own
    }

    fn end(&self) {
        self.client.hang_up();
        self.browser.end();
    }

    fn take_command(self: &Arc<Self>, text: String) {
        let Ok(command) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        let own = self.own();
        let verdict = {
            let state = self.state();
            let session = command["sessionId"].as_str();
            judge(
                command["method"].as_str().unwrap_or_default(),
                &command["params"],
                &Reach {
                    own: &own,
                    hosts: &state.hosts,
                    to_browser: session
                        .is_none_or(|session| state.browser_sessions.contains(session)),
                    page: session
                        .and_then(|session| state.sessions.get(session))
                        .map(String::as_str),
                },
            )
        };
        match verdict {
            Verdict::Forward => {
                let _ = self.browser.forward(text);
            }
            Verdict::Answer(result) => self.reply(&command, Ok(result)),
            Verdict::Refuse(reason) => self.reply(&command, Err(reason)),
            Verdict::Do(task) => {
                // Opening a tab takes a while, and the other pages go on meanwhile.
                let relay = self.clone();
                thread::spawn(move || {
                    let result = relay.perform(task, &command);
                    relay.reply(&command, result);
                });
            }
        }
    }

    fn reply(&self, command: &Value, result: Result<Value, String>) {
        let mut reply = json!({ "id": command["id"] });
        match result {
            Ok(result) => reply["result"] = result,
            Err(message) => reply["error"] = json!({ "code": -32000, "message": message }),
        }
        if let Some(session) = command["sessionId"].as_str() {
            reply["sessionId"] = json!(session);
        }
        let _ = self.client.send(reply.to_string());
    }

    fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        self.browser.ask(method, params, None, COMMAND_TIMEOUT)
    }

    fn perform(&self, task: Task, command: &Value) -> Result<Value, String> {
        let params = &command["params"];
        match task {
            Task::FollowPages => {
                self.state().follows = true;
                for target in self.tabs.wake() {
                    // A page that closes at this moment is one page less, not a failure.
                    let _ = self.attach(&target);
                }
                Ok(json!({}))
            }
            Task::OpenTab => {
                let url = params["url"].as_str().filter(|url| !url.is_empty());
                let target = self.tabs.open(url.unwrap_or("about:blank"))?;
                let follows = self.state().follows;
                if follows {
                    self.attach(&target)?;
                }
                Ok(json!({ "targetId": target }))
            }
            Task::CloseTab(target) => {
                self.tabs.close(&target)?;
                self.state().adopted.remove(&target);
                Ok(json!({ "success": true }))
            }
            Task::ListOwnPages => Ok(json!({ "targetInfos": self.own_pages()? })),
            Task::ReadOwnCookies => {
                let hosts: Vec<String> = self
                    .own_pages()?
                    .iter()
                    .filter_map(|page| host_of(page["url"].as_str()?))
                    .collect();
                self.state().hosts.extend(hosts);
                let mut answer = self.browser.ask(
                    command["method"].as_str().unwrap_or_default(),
                    params.clone(),
                    command["sessionId"].as_str(),
                    COMMAND_TIMEOUT,
                )?;
                let state = self.state();
                let reach = Reach {
                    own: &HashSet::new(),
                    hosts: &state.hosts,
                    to_browser: true,
                    page: None,
                };
                if let Some(cookies) = answer["cookies"].as_array_mut() {
                    cookies.retain(|cookie| {
                        cookie["domain"]
                            .as_str()
                            .is_some_and(|domain| reach.has_site(domain))
                    });
                }
                Ok(answer)
            }
            Task::JoinBrowser => {
                let answer = self.ask("Target.attachToBrowserTarget", json!({}))?;
                if let Some(session) = answer["sessionId"].as_str() {
                    self.state().browser_sessions.insert(session.to_owned());
                }
                Ok(answer)
            }
        }
    }

    fn own_pages(&self) -> Result<Vec<Value>, String> {
        let own = self.own();
        let answer = self.ask("Target.getTargets", json!({}))?;
        Ok(answer["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|page| page["targetId"].as_str().is_some_and(|id| own.contains(id)))
            .cloned()
            .collect())
    }

    /// Announces a page to the client, once. Returns after the client was told.
    fn attach(&self, target: &str) -> Result<(), String> {
        let _attaching = self
            .attaching
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self.state().attached.contains(target) {
            return Ok(());
        }
        self.ask(
            "Target.attachToTarget",
            json!({ "targetId": target, "flatten": true }),
        )
        .map(|_| ())
    }

    fn take_event(self: &Arc<Self>, text: String) {
        let Ok(message) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        if !self.browser.settle(&message) && self.is_for_client(&message) {
            let _ = self.client.send(text);
        }
    }

    /// Takes note of an event. Returns whether the client gets it too.
    fn is_for_client(self: &Arc<Self>, message: &Value) -> bool {
        let params = &message["params"];
        let of_browser = message["sessionId"].is_null();
        match message["method"].as_str() {
            Some("Target.targetCreated") if of_browser => {
                let follows = self.state().follows;
                if follows && params["targetInfo"]["type"] == "page" {
                    let (relay, page) = (self.clone(), params["targetInfo"].clone());
                    thread::spawn(move || relay.consider(&page));
                }
                false
            }
            Some(
                "Target.targetInfoChanged" | "Target.targetDestroyed" | "Target.targetCrashed",
            ) if of_browser => false,
            Some("Target.attachedToTarget") => {
                let page = &params["targetInfo"];
                if let (Some(session), Some(target)) =
                    (params["sessionId"].as_str(), page["targetId"].as_str())
                {
                    let mut state = self.state();
                    if page["type"] == "browser" {
                        state.browser_sessions.insert(session.to_owned());
                    } else {
                        state.sessions.insert(session.to_owned(), target.to_owned());
                    }
                    if of_browser {
                        state.attached.insert(target.to_owned());
                        state.hosts.extend(page["url"].as_str().and_then(host_of));
                    }
                }
                true
            }
            Some("Target.detachedFromTarget") => {
                if let Some(session) = params["sessionId"].as_str() {
                    let mut state = self.state();
                    state.browser_sessions.remove(session);
                    if let Some(target) = state.sessions.remove(session)
                        && of_browser
                    {
                        state.attached.remove(&target);
                    }
                }
                true
            }
            Some("Page.frameNavigated") => {
                let frame = &params["frame"];
                let mut state = self.state();
                // Frames of other sites have sessions of their own, and their cookies are not of
                // the page.
                let in_page = message["sessionId"]
                    .as_str()
                    .and_then(|session| state.sessions.get(session))
                    .is_some_and(|target| state.attached.contains(target));
                if in_page && frame["parentId"].is_null() {
                    state.hosts.extend(frame["url"].as_str().and_then(host_of));
                }
                true
            }
            Some(_) | None => true,
        }
    }

    /// Announces a page that has just appeared, if it is of the agent.
    fn consider(&self, page: &Value) {
        let Some(target) = page["targetId"].as_str() else {
            return;
        };
        let opened_by_own = page["openerId"]
            .as_str()
            .is_some_and(|opener| self.own().contains(opener));
        if opened_by_own || self.tabs.is_mine(target) {
            self.state().adopted.insert(target.to_owned());
            let _ = self.attach(target);
        }
    }
}

#[cfg(test)]
#[path = "playwright_tests.rs"]
mod tests;
