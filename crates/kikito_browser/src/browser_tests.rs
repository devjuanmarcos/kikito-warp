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
fn a_vanished_page_is_an_error_instead_of_another_page() {
    let pages = [page("a", "https://a.dev/"), page("b", "https://b.dev/")];
    let chosen = |wanted| choose_page(&pages, wanted).map(|page| page.map(|page| page.id.as_str()));
    assert_eq!(chosen(None), Ok(None));
    assert_eq!(chosen(Some("b")), Ok(Some("b")));
    assert!(chosen(Some("gone")).unwrap_err().contains("browser_open"));
}

#[test]
fn commands_that_reach_other_tabs_are_blocked() {
    for method in [
        "Target.closeTarget",
        "Browser.close",
        "Storage.getCookies",
        "Network.getAllCookies",
        "Fetch.enable",
        "Page.close",
    ] {
        assert!(is_blocked_command(method), "{method}");
    }
    for method in [
        "Emulation.setTimezoneOverride",
        "Page.printToPDF",
        "Network.setExtraHTTPHeaders",
    ] {
        assert!(!is_blocked_command(method), "{method}");
    }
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
fn a_late_answer_leaves_the_result_unknown() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("mute", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        while socket.read().is_ok() {}
    });
    let mut session = Session::connect(target).unwrap();
    let mut ask = |method: &str| {
        ACTION_DEADLINE.set(Some(Instant::now() + Duration::from_millis(100)));
        let error = session.call(method, json!({})).unwrap_err();
        ACTION_DEADLINE.set(None);
        error
    };
    let started = Instant::now();
    assert!(!ask("Runtime.evaluate").contains(UNKNOWN));
    assert!(ask("Input.insertText").starts_with(UNKNOWN));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(session.spent);
}

#[test]
fn the_time_in_line_counts() {
    let long_ago = Instant::now().checked_sub(ACTION_LIMIT).unwrap();
    let run = |name| {
        arrived(long_ago);
        limited(name, &json!({}), || Ok(ACTION_DEADLINE.get()))
    };
    assert!(run("browser_click").unwrap_err().contains("pode repetir"));
    assert!(run("browser_open").unwrap().is_some());
    assert!(run("browser_wait").unwrap().is_some());
    assert_eq!(run("browser_batch").unwrap(), None);
    // The first step of a batch takes the time the batch waited, and the next ones do not.
    assert!(limited("browser_click", &json!({}), || Ok(())).is_err());
    assert!(limited("browser_click", &json!({}), || Ok(())).is_ok());
    assert_eq!(ACTION_DEADLINE.get(), None);
}

#[test]
fn the_next_call_finds_the_connection_open() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("kept", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let log = sent.clone();
    thread::spawn(move || {
        // Only one connection is ever accepted.
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        while let Ok(Message::Text(text)) = socket.read() {
            let request: Value = serde_json::from_str(text.as_str()).unwrap();
            log.lock().unwrap().push((
                request["method"].as_str().unwrap().to_owned(),
                request["params"]["enabled"].clone(),
            ));
            let reply = json!({ "id": request["id"], "result": {} });
            socket.send(Message::text(reply.to_string())).unwrap();
        }
    });
    let mut session = Session::connect(target).unwrap();
    session.kept = true;
    session.acting = true;
    session.probe().unwrap();
    drop(session);

    let mut session = idle::take("kept").unwrap();
    assert!(!session.acting);
    session.probe().unwrap();
    let sent = sent.lock().unwrap().clone();
    let last = |method: &str| sent.iter().rev().find(|(name, _)| name == method).unwrap();
    assert_eq!(last(INTERCEPT_FILES).1, false);
    assert_eq!(last(EMULATE_FOCUS).1, false);
    assert!(sent.iter().any(|(method, _)| method == "Page.disable"));

    assert!(idle::take("kept").is_none());
    session.spent = true;
    drop(session);
    assert!(idle::take("kept").is_none());
}

#[test]
fn element_numbers_only_grow() {
    note_refs(
        "numbered",
        &json!({ "elements": [{ "ref": 4 }, { "ref": 9 }] }),
    );
    note_refs("numbered", &json!({ "states": [{ "ref": 2 }] }));
    note_refs("numbered", &json!("nada visível mudou até agora"));
    assert_eq!(highest_ref("numbered"), 9);
    replace_current("numbered", "numbered again");
    assert_eq!(highest_ref("numbered again"), 9);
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
    (server.join().unwrap(), std::mem::take(&mut session.dialogs))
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
    assert_eq!(
        expression(json!({ "label": "Salvar" })).unwrap(),
        r#"__kikito.named("Salvar")"#
    );
    assert!(expression(json!({})).is_err());
}

#[test]
fn a_missing_number_is_not_waited_for() {
    assert!(is_final("__kikito.find(7, null)", "não existe"));
    assert!(!is_final("__kikito.find(null, \"a\")", "nenhum elemento"));
    assert!(!is_final("__kikito.named(\"a\")", "nenhum elemento"));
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
fn typing_needs_at_most_one_place() {
    for arguments in [
        json!({ "text": "a", "x": 1 }),
        json!({ "text": "a", "ref": 1, "x": 1, "y": 1 }),
    ] {
        let error = type_text(&arguments).unwrap_err();
        assert!(error.contains("um só campo"), "{error}");
    }
}

#[test]
fn a_call_keeps_its_page_while_others_open_theirs() {
    on_page(Some("mine".to_owned()), || {
        thread::spawn(|| on_page(None, || remember("other")))
            .join()
            .unwrap();
        assert_eq!(remembered().as_deref(), Some("mine"));
        on_page(Some("step".to_owned()), || {
            assert_eq!(remembered().as_deref(), Some("step"));
        });
        replace_current("mine", "revived");
        assert_eq!(remembered().as_deref(), Some("revived"));
    });
    assert_eq!(current_page().as_deref(), Some("other"));
}

/// A page that sends `events` right after answering the first command.
fn talking_page(events: Vec<Value>) -> PageTarget {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut target = page("p", "https://a.dev/");
    target.ws_url = format!("ws://{}/", listener.local_addr().unwrap());
    thread::spawn(move || {
        let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
        let mut events = events.into_iter();
        while let Ok(Message::Text(text)) = socket.read() {
            let request: Value = serde_json::from_str(text.as_str()).unwrap();
            let reply = json!({
                "id": request["id"],
                "result": { "result": { "value": "complete" } },
            });
            socket.send(Message::text(reply.to_string())).unwrap();
            for event in events.by_ref() {
                thread::sleep(Duration::from_millis(40));
                socket.send(Message::text(event.to_string())).unwrap();
            }
        }
    });
    target
}

#[test]
fn a_navigation_is_followed_until_its_document_arrives() {
    let mut session = Session::connect(talking_page(vec![
        json!({ "method": "Page.frameStartedLoading", "params": { "frameId": "p" } }),
        json!({ "method": "Page.frameNavigated", "params": { "frame": { "id": "p" } } }),
    ]))
    .unwrap();
    session.call("Input.dispatchMouseEvent", json!({})).unwrap();
    session.wait_until_loaded(Duration::from_secs(5));
    assert!(session.arrived && !session.leaving);
}

#[test]
fn a_quiet_page_is_not_waited_for() {
    let mut session = Session::connect(talking_page(Vec::new())).unwrap();
    session.call("Input.dispatchMouseEvent", json!({})).unwrap();
    let started = Instant::now();
    session.wait_until_loaded(Duration::from_secs(5));
    let elapsed = started.elapsed();
    assert!(elapsed >= NAVIGATION_START, "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(400), "{elapsed:?}");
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
        while socket.read().is_ok() {}
    });
    let started = Instant::now();
    let mut session = Session::connect(target).unwrap();
    assert_eq!(session.probe().unwrap_err(), CRASHED);
    assert!(session.crashed);
    assert!(started.elapsed() < PROBE_TIMEOUT);
    drop(session);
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
