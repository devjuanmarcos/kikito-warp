use serde_json::json;

use super::*;

#[test]
fn initialize_echoes_the_client_protocol_version() {
    let reply = handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26", "capabilities": {} },
    }))
    .unwrap();
    assert_eq!(reply["id"], 1);
    assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(reply["result"]["serverInfo"]["name"], "kikito");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
}

#[test]
fn notifications_get_no_reply() {
    assert!(
        handle_message(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .is_none()
    );
}

#[test]
fn tools_list_names_every_tool() {
    let reply =
        handle_message(&json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/list" })).unwrap();
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    for expected in [
        "kikito_status",
        "kikito_action",
        "api_list",
        "docker_ps",
        "docker_logs",
        "browser_status",
        "browser_open",
        "browser_read",
        "browser_click",
        "browser_screenshot",
        "browser_close",
        "kikito_update_check",
    ] {
        assert!(names.contains(&expected), "missing {expected}");
    }
}

#[test]
fn unknown_tool_is_a_protocol_error() {
    let reply = handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": { "name": "nope", "arguments": {} },
    }))
    .unwrap();
    assert_eq!(reply["error"]["code"], INVALID_PARAMS);
}

#[test]
fn tool_failures_are_reported_in_the_result() {
    let reply = handle_message(&json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": { "name": "docker_control", "arguments": { "container": "x", "operation": "rm" } },
    }))
    .unwrap();
    assert_eq!(reply["result"]["isError"], true);
}

#[test]
fn unknown_method_is_reported() {
    let reply = handle_message(&json!({ "jsonrpc": "2.0", "id": 9, "method": "foo/bar" })).unwrap();
    assert_eq!(reply["error"]["code"], METHOD_NOT_FOUND);
}

#[test]
fn serve_answers_each_line() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        "\n\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        "not json\n",
    );
    let mut output = Vec::new();
    serve(input.as_bytes(), &mut output).unwrap();
    let lines: Vec<serde_json::Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["result"], json!({}));
    assert_eq!(lines[1]["error"]["code"], PARSE_ERROR);
}

#[test]
fn every_call_is_answered_before_the_server_ends() {
    let input: String = (0..20)
        .map(|id| {
            let call = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": "kikito_guia", "arguments": {} },
            });
            format!("{call}\n")
        })
        .collect();
    let mut output = Vec::new();
    serve(input.as_bytes(), &mut output).unwrap();
    let ids: Vec<u64> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .map(|reply| reply["id"].as_u64().unwrap())
        .collect();
    // Tools outside the browser keep their order.
    assert_eq!(ids, (0..20).collect::<Vec<_>>());
}

#[test]
fn invalid_utf8_is_a_parse_error_and_the_server_keeps_serving() {
    let input = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"caf\xe9\"}\n\xff\xfe\n\
        {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}";
    let mut output = Vec::new();
    serve(&input[..], &mut output).unwrap();
    let lines: Vec<serde_json::Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["error"]["code"], PARSE_ERROR);
    assert_eq!(lines[1]["error"]["code"], PARSE_ERROR);
    assert_eq!(lines[2]["id"], 2);
}

#[test]
fn non_object_messages_and_empty_batches_are_invalid_requests() {
    for message in [json!(7), json!("ping"), json!(null), json!([])] {
        let reply = handle_message(&message).unwrap();
        assert_eq!(reply["error"]["code"], INVALID_REQUEST, "{message}");
        assert!(reply["id"].is_null());
    }
    let batch = handle_message(&json!([
        1,
        { "jsonrpc": "2.0", "id": 3, "method": "ping" },
    ]))
    .unwrap();
    assert_eq!(batch[0]["error"]["code"], INVALID_REQUEST);
    assert_eq!(batch[1]["id"], 3);
}
