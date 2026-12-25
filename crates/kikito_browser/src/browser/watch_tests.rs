use super::*;

fn event(method: &str, params: Value) -> Value {
    json!({ "method": method, "params": params })
}

#[test]
fn requests_are_followed_until_they_answer_or_fail() {
    let mut requests = VecDeque::new();
    let sent = |id: &str, url: &str, time: f64| {
        event(
            "Network.requestWillBeSent",
            json!({
                "requestId": id, "timestamp": time, "type": "Fetch",
                "request": { "method": "POST", "url": url, "headers": {}, "postData": "a=1" },
            }),
        )
    };
    note_request(&mut requests, &sent("1", "https://a.dev/api", 10.));
    assert_eq!(requests[0].summary()["pending"], true);
    note_request(
        &mut requests,
        &event(
            "Network.responseReceived",
            json!({ "requestId": "1", "response": { "status": 500, "headers": {} } }),
        ),
    );
    note_request(
        &mut requests,
        &event(
            "Network.loadingFinished",
            json!({ "requestId": "1", "timestamp": 10.25, "encodedDataLength": 12 }),
        ),
    );
    let answered = requests[0].summary();
    assert_eq!(answered["status"], 500);
    assert_eq!(answered["ms"], 250);
    assert_eq!(answered["type"], "fetch");
    assert!(failed(&answered));

    note_request(&mut requests, &sent("2", "https://b.dev/", 11.));
    note_request(
        &mut requests,
        &event(
            "Network.loadingFailed",
            json!({ "requestId": "2", "timestamp": 11., "errorText": "net::ERR_FAILED" }),
        ),
    );
    assert_eq!(requests[1].summary()["error"], "net::ERR_FAILED");
}

#[test]
fn a_redirect_keeps_both_requests() {
    let mut requests = VecDeque::new();
    for (url, redirect) in [
        ("http://a.dev/", Value::Null),
        ("https://a.dev/", json!({ "status": 301, "headers": {} })),
    ] {
        note_request(
            &mut requests,
            &event(
                "Network.requestWillBeSent",
                json!({
                    "requestId": "1", "redirectResponse": redirect,
                    "request": { "method": "GET", "url": url },
                }),
            ),
        );
    }
    assert_eq!(requests[0].summary()["status"], 301);
    assert_eq!(requests[1].id, "1");
    assert_ne!(requests[0].id, requests[1].id);
}

#[test]
fn secrets_are_hidden() {
    let headers = masked_headers(&json!({
        "Authorization": "Bearer abc", "Set-Cookie": "s=1", "X-Api-Key": "k", "Accept": "*/*",
    }));
    assert_eq!(headers["Authorization"], HIDDEN);
    assert_eq!(headers["Set-Cookie"], HIDDEN);
    assert_eq!(headers["X-Api-Key"], HIDDEN);
    assert_eq!(headers["Accept"], "*/*");
    let body = masked_body(r#"{"usuario":"ana","login":{"senha":"123"}}"#);
    assert!(body.contains("ana") && !body.contains("123"), "{body}");
    assert_eq!(
        masked_body("user=ana&password=123"),
        format!("user=ana&password={HIDDEN}")
    );
    assert_eq!(masked_body("texto livre"), "texto livre");
}

#[test]
fn console_events_become_entries() {
    let log = event(
        "Runtime.consoleAPICalled",
        json!({
            "type": "warning",
            "args": [{ "type": "string", "value": "cuidado" }, { "type": "number", "value": 3 }],
            "stackTrace": { "callFrames": [{ "url": "https://a.dev/app.js", "lineNumber": 9 }] },
        }),
    );
    assert_eq!(
        console_entry(&log).unwrap(),
        json!({ "level": "warning", "text": "cuidado 3", "source": "https://a.dev/app.js:10" })
    );
    let exception = event(
        "Runtime.exceptionThrown",
        json!({
            "exceptionDetails": {
                "text": "Uncaught", "exception": { "description": "TypeError: x" },
            },
        }),
    );
    let exception = console_entry(&exception).unwrap();
    assert_eq!(exception["text"], "TypeError: x");
    assert!(is_error(&exception));
    let browser = event(
        "Log.entryAdded",
        json!({ "entry": { "level": "error", "text": "404", "url": "https://a.dev/x.png" } }),
    );
    assert_eq!(
        console_entry(&browser).unwrap()["source"],
        "https://a.dev/x.png"
    );
    let crash = console_entry(&event("Inspector.targetCrashed", json!({}))).unwrap();
    assert!(is_error(&crash));
    assert!(console_entry(&event("Page.loadEventFired", json!({}))).is_none());
}
