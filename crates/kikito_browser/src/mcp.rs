//! Minimal MCP server: newline-delimited JSON-RPC 2.0 over stdio, tools capability only.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

use crate::tools::{self, Content};

/// Protocol revision answered when the client does not propose one.
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "kikito";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// Serves requests until the client closes the input stream.
pub fn serve(mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        // Read as bytes: a line that is not UTF-8 is one bad message, not the end of the stream.
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let reply = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => handle_message(&message),
            Err(err) => Some(error_response(
                Value::Null,
                PARSE_ERROR,
                &format!("JSON inválido: {err}"),
            )),
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
}

/// Returns the response to one message, or `None` for notifications.
pub(crate) fn handle_message(message: &Value) -> Option<Value> {
    if let Some(batch) = message.as_array() {
        if batch.is_empty() {
            return Some(error_response(Value::Null, INVALID_REQUEST, "lote vazio"));
        }
        let replies: Vec<Value> = batch.iter().filter_map(handle_message).collect();
        return (!replies.is_empty()).then_some(Value::Array(replies));
    }
    if !message.is_object() {
        return Some(error_response(
            Value::Null,
            INVALID_REQUEST,
            "a mensagem precisa ser um objeto JSON",
        ));
    }
    let id = message.get("id").cloned();
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // Responses to server-initiated requests are never expected, so anything without a
        // method is either one of those (ignored) or malformed.
        return id.map(|id| error_response(id, INVALID_REQUEST, "mensagem sem método"));
    };
    let id = id?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => success_response(id, initialize_result(&params)),
        "ping" => success_response(id, json!({})),
        "tools/list" => success_response(id, json!({ "tools": tools::definitions() })),
        "tools/call" => match call_tool(&params) {
            Ok(result) => success_response(id, result),
            Err(message) => error_response(id, INVALID_PARAMS, &message),
        },
        "resources/list" => success_response(id, json!({ "resources": [] })),
        "prompts/list" => success_response(id, json!({ "prompts": [] })),
        other => error_response(
            id,
            METHOD_NOT_FOUND,
            &format!("método desconhecido: {other}"),
        ),
    })
}

fn initialize_result(params: &Value) -> Value {
    let protocol_version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_PROTOCOL_VERSION);
    json!({
        "protocolVersion": protocol_version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
        "instructions": tools::INSTRUCTIONS,
    })
}

/// Runs a tool. Tool failures are reported inside the result (`isError`) so the model can read
/// them; only an unknown tool or malformed call is a protocol error.
fn call_tool(params: &Value) -> Result<Value, String> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or("tools/call sem nome de ferramenta")?;
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let outcome =
        tools::call(name, &arguments).ok_or(format!("ferramenta desconhecida: {name}"))?;
    let (content, is_error) = match outcome {
        Ok(items) => (items.into_iter().map(content_json).collect(), false),
        Err(text) => (vec![json!({ "type": "text", "text": text })], true),
    };
    Ok(json!({ "content": content, "isError": is_error }))
}

fn content_json(content: Content) -> Value {
    match content {
        Content::Text(text) => json!({ "type": "text", "text": text }),
        Content::Image { data, mime } => json!({ "type": "image", "data": data, "mimeType": mime }),
    }
}

fn success_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
