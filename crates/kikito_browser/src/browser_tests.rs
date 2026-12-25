use std::sync::Arc;

use serde_json::json;

use super::*;

#[test]
fn port_file_first_line_is_the_port() {
    assert_eq!(
        parse_port_file("53412\n/devtools/browser/abc\n"),
        Some(53412)
    );
    assert_eq!(parse_port_file("0\n"), None);
    assert_eq!(parse_port_file("lixo"), None);
    assert_eq!(parse_port_file(""), None);
}

#[test]
fn explicit_unreachable_endpoint_is_reported() {
    let error = status(&json!({ "endpoint": "http://127.0.0.1:1" })).unwrap_err();
    assert!(error.contains("não respondeu"), "{error}");
}

#[test]
fn urls_keep_their_scheme_and_local_hosts_use_http() {
    assert_eq!(
        normalize_url("data:text/html,<p>oi</p>"),
        "data:text/html,<p>oi</p>"
    );
    assert_eq!(normalize_url("about:blank"), "about:blank");
    assert_eq!(normalize_url("file:///C:/x.html"), "file:///C:/x.html");
    assert_eq!(normalize_url("https://a.dev"), "https://a.dev");
    assert_eq!(normalize_url("localhost:3000/x"), "http://localhost:3000/x");
    assert_eq!(normalize_url("127.0.0.1:8080"), "http://127.0.0.1:8080");
    assert_eq!(normalize_url("app.localhost"), "http://app.localhost");
    assert_eq!(normalize_url("example.com"), "https://example.com");
}

#[test]
fn invalid_conditions_fail_fast() {
    assert!(is_script_error(
        "SyntaxError: Failed to execute 'querySelector'"
    ));
    assert!(is_script_error("'##' is not a valid selector."));
    assert!(!is_script_error("Cannot find context with specified id"));
}

fn page(id: &str, url: &str) -> PageTarget {
    PageTarget {
        id: id.to_owned(),
        title: String::new(),
        url: url.to_owned(),
        ws_url: String::new(),
    }
}

#[test]
fn a_vanished_page_is_an_error_instead_of_the_visible_page() {
    let pages = [page("a", "https://a.dev/"), page("b", "https://b.dev/")];
    let chosen = |target_id, remembered| {
        choose_page(&pages, target_id, remembered).map(|page| page.map(|page| page.id.as_str()))
    };
    assert_eq!(chosen(None, None), Ok(None));
    assert_eq!(chosen(None, Some("b")), Ok(Some("b")));
    assert_eq!(chosen(Some("a"), Some("gone")), Ok(Some("a")));
    assert!(
        chosen(None, Some("gone"))
            .unwrap_err()
            .contains("browser_open")
    );
    assert!(chosen(Some("gone"), Some("a")).is_err());
}

#[test]
fn the_opened_page_is_told_apart_from_other_new_pages() {
    let id = |pages: &[PageTarget], query| opened_page(pages, query).map(|page| page.id.clone());
    let restored = page("restored", "https://old.dev/x");
    let pages = [
        restored.clone(),
        page("mine", "http://localhost:3000/login"),
    ];
    assert_eq!(id(&pages, "localhost:3000/login").as_deref(), Some("mine"));
    assert_eq!(id(&pages, "http://localhost:3000").as_deref(), Some("mine"));
    assert_eq!(id(&pages, "localhost:4000"), None);
    let search = [
        restored,
        page("mine", "https://duckduckgo.com/?q=p%C3%A3o%20doce"),
    ];
    assert_eq!(id(&search, "pão doce").as_deref(), Some("mine"));
    let twins = [page("1", "https://a.dev/"), page("2", "https://a.dev/")];
    assert_eq!(id(&twins, "a.dev"), None);
}

#[test]
fn local_files_are_not_opened_as_searches() {
    for path in [
        "file:///D:/x.html",
        " FILE:/x",
        r"D:\x.html",
        "d:/x",
        r"\\host\x",
    ] {
        assert!(is_local_file(path), "{path}");
        let error = open(&json!({ "url": path })).unwrap_err();
        assert!(error.contains("arquivos locais"), "{error}");
    }
    for address in [
        "localhost:3000",
        "a.dev",
        "arquivo: teste",
        "https://a.dev/file:x",
        "é:/x",
    ] {
        assert!(!is_local_file(address), "{address}");
    }
}

#[test]
fn waits_are_bounded() {
    assert_eq!(wait_timeout(&json!({})), DEFAULT_WAIT);
    assert_eq!(wait_timeout(&json!({ "timeout_secs": 3 })).as_secs(), 3);
    assert_eq!(wait_timeout(&json!({ "timeout_secs": u64::MAX })), MAX_WAIT);
    assert_eq!(time_left(Instant::now()), Duration::from_millis(1));
}

/// A DevTools endpoint that records mouse events and drops the first connection on `drop_on`.
fn mouse_server(drop_on: &'static str) -> (PageTarget, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("p", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    thread::spawn(move || {
        for (connection, stream) in listener.incoming().enumerate() {
            let mut socket = tungstenite::accept(stream.unwrap()).unwrap();
            while let Ok(Message::Text(text)) = socket.read() {
                let request: Value = serde_json::from_str(text.as_str()).unwrap();
                if let Some(kind) = request["params"]["type"].as_str() {
                    log.lock().unwrap().push(kind.to_owned());
                    if connection == 0 && kind == drop_on {
                        break;
                    }
                }
                let reply = json!({ "id": request["id"], "result": {} }).to_string();
                socket.send(Message::text(reply)).unwrap();
            }
        }
    });
    (target, events)
}

#[test]
fn a_click_is_retried_only_before_the_press() {
    let (target, events) = mouse_server("mouseMoved");
    let click = |target| {
        gesture_at(
            &mut Session::connect(target).unwrap(),
            1.,
            1.,
            Gesture::Click,
        )
    };
    click(target).unwrap();
    assert_eq!(
        *events.lock().unwrap(),
        ["mouseMoved", "mouseMoved", "mousePressed", "mouseReleased"]
    );

    for (drop_on, expected) in [
        ("mousePressed", &["mouseMoved", "mousePressed"][..]),
        (
            "mouseReleased",
            &["mouseMoved", "mousePressed", "mouseReleased"][..],
        ),
    ] {
        let (target, events) = mouse_server(drop_on);
        let error = click(target).unwrap_err();
        assert!(error.contains("não confirmou"), "{error}");
        assert_eq!(*events.lock().unwrap(), expected);
    }
}

#[test]
fn only_dialogs_with_a_choice_follow_the_agent_setting() {
    for accept_dialogs in [false, true] {
        assert!(accepts_dialog("alert", accept_dialogs));
        assert!(accepts_dialog("beforeunload", accept_dialogs));
        assert_eq!(accepts_dialog("confirm", accept_dialogs), accept_dialogs);
        assert_eq!(accepts_dialog("prompt", accept_dialogs), accept_dialogs);
    }
}

/// Runs one evaluation on a page that opens a confirm, returning the answer it got, if any.
fn answer_to_confirm(accept_dialogs: Option<bool>) -> (Option<bool>, Vec<Value>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("p", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        let request: Value =
            serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
        let opening = json!({
            "method": "Page.javascriptDialogOpening",
            "params": { "type": "confirm", "message": "Apagar?" },
        });
        socket.send(Message::text(opening.to_string())).unwrap();
        let answer = accept_dialogs.map(|_| {
            let answer: Value =
                serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
            assert_eq!(answer["method"], "Page.handleJavaScriptDialog");
            answer["params"]["accept"].as_bool().unwrap()
        });
        let reply = json!({ "id": request["id"], "result": {} });
        socket.send(Message::text(reply.to_string())).unwrap();
        answer
    });
    let mut session = Session::connect(target).unwrap();
    session.accept_dialogs = accept_dialogs;
    session.call("Runtime.evaluate", json!({})).unwrap();
    (server.join().unwrap(), session.dialogs)
}

#[test]
fn dialogs_opened_by_the_agent_are_answered_and_reported() {
    for accept in [false, true] {
        let (answer, dialogs) = answer_to_confirm(Some(accept));
        assert_eq!(answer, Some(accept));
        assert_eq!(
            dialogs,
            [json!({ "type": "confirm", "message": "Apagar?", "accepted": accept })]
        );
    }
    assert_eq!(answer_to_confirm(None), (None, Vec::new()));
}

#[test]
fn elements_are_named_by_number_or_escaped_selector() {
    let expression = |arguments| target_expression(&arguments);
    assert_eq!(
        expression(json!({ "ref": 7, "selector": "a" })).unwrap(),
        "__kikito.find(7, null)"
    );
    assert_eq!(
        expression(json!({ "selector": "a[title=\"x'y\"]" })).unwrap(),
        r#"__kikito.find(null, "a[title=\"x'y\"]")"#
    );
    assert!(expression(json!({})).is_err());
}

#[test]
fn a_missing_number_is_not_waited_for() {
    assert!(is_final("__kikito.find(7, null)", "não existe"));
    assert!(!is_final("__kikito.find(null, \"a\")", "nenhum elemento"));
    assert!(is_final(
        "__kikito.find(null, \"##\")",
        "'##' is not a valid selector."
    ));
}

#[test]
fn page_errors_lose_their_stack() {
    assert_eq!(
        page_error("Error: sem opção\n    at x (<anonymous>:1:1)"),
        "sem opção"
    );
    assert_eq!(page_error("TypeError: x"), "TypeError: x");
}

#[test]
fn clicks_need_exactly_one_place() {
    for arguments in [
        json!({}),
        json!({ "x": 1 }),
        json!({ "ref": 1, "x": 1, "y": 1 }),
    ] {
        assert!(
            click(&arguments).unwrap_err().contains("onde clicar"),
            "{arguments}"
        );
    }
}

#[test]
fn waits_combine_their_conditions() {
    let (condition, failure) = wait_condition(&json!({ "text": "Ok", "url": "/fim" }));
    assert_eq!(
        condition,
        r#"__kikito.includes("Ok") && location.href.includes("/fim")"#
    );
    assert!(failure.contains("não apareceu"), "{failure}");
    let (condition, failure) = wait_condition(&json!({ "selector": ".x", "gone": true }));
    assert_eq!(condition, r#"!(__kikito.exists(".x"))"#);
    assert!(failure.contains("não sumiu"), "{failure}");
}

#[test]
fn a_crashed_page_is_reported_at_once() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("p", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        let request: Value =
            serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
        for message in [
            json!({ "method": "Inspector.targetCrashed", "params": {} }),
            json!({ "id": request["id"], "result": {} }),
        ] {
            socket.send(Message::text(message.to_string())).unwrap();
        }
    });
    let started = Instant::now();
    let mut session = Session::connect(target).unwrap();
    assert_eq!(session.probe().unwrap_err(), CRASHED);
    assert!(session.crashed);
    assert!(started.elapsed() < PROBE_TIMEOUT);
    server.join().unwrap();
}

#[test]
fn uploads_need_existing_files() {
    assert!(
        upload(&json!({ "files": [] }))
            .unwrap_err()
            .contains("caminho completo")
    );
    assert!(
        upload(&json!({ "files": ["a.png"] }))
            .unwrap_err()
            .contains("caminho completo")
    );
    let missing = std::env::temp_dir().join("kikito-nao-existe.png");
    let error = upload(&json!({ "files": [missing] })).unwrap_err();
    assert!(error.contains("não encontrado"), "{error}");
}
