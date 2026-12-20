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
fn element_reference_becomes_a_ref_selector() {
    let expression = element_expression(&json!({ "ref": 7 })).unwrap();
    assert!(
        expression.contains(r#"[data-kikito-ref=\"7\"]"#),
        "{expression}"
    );
}

#[test]
fn css_selector_is_escaped_into_javascript() {
    let expression = element_expression(&json!({ "selector": "a[title=\"x'y\"]" })).unwrap();
    assert!(expression.contains(r#""a[title=\"x'y\"]""#), "{expression}");
}

#[test]
fn element_needs_ref_or_selector() {
    assert!(element_expression(&json!({})).is_err());
}

#[test]
fn named_keys_have_virtual_key_codes() {
    assert_eq!(key_definition("Enter").map(|key| key.2), Some(13));
    assert_eq!(key_definition("ArrowDown").map(|key| key.2), Some(40));
    assert!(key_definition("Foo").is_none());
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
fn console_events_become_entries() {
    let log = json!({
        "method": "Runtime.consoleAPICalled",
        "params": {
            "type": "warning",
            "args": [{ "type": "string", "value": "cuidado" }, { "type": "number", "value": 3 }],
            "stackTrace": { "callFrames": [{ "url": "https://a.dev/app.js", "lineNumber": 9 }] }
        }
    });
    assert_eq!(
        console_entry(&log).unwrap(),
        json!({ "level": "warning", "text": "cuidado 3", "source": "https://a.dev/app.js:10" })
    );
    let exception = json!({
        "method": "Runtime.exceptionThrown",
        "params": { "exceptionDetails": { "text": "Uncaught", "exception": { "description": "TypeError: x" } } }
    });
    assert_eq!(console_entry(&exception).unwrap()["text"], "TypeError: x");
    let browser = json!({
        "method": "Log.entryAdded",
        "params": { "entry": { "level": "error", "text": "404", "url": "https://a.dev/x.png" } }
    });
    assert_eq!(
        console_entry(&browser).unwrap()["source"],
        "https://a.dev/x.png"
    );
    assert!(console_entry(&json!({ "method": "Page.loadEventFired", "params": {} })).is_none());
}

#[test]
fn invalid_conditions_fail_fast() {
    assert!(is_script_error(
        "SyntaxError: Failed to execute 'querySelector'"
    ));
    assert!(is_script_error("'##' is not a valid selector."));
    assert!(!is_script_error("Cannot find context with specified id"));
}
