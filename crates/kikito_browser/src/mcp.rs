//! Minimal MCP server: newline-delimited JSON-RPC 2.0 over stdio, tools capability only.

use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use serde_json::{Value, json};

use crate::browser;
use crate::tools::{self, Content};
use crate::turns::{Needs, Queue};

/// Protocol revision answered when the client does not propose one.
const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";
const SERVER_NAME: &str = "kikito";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const INTERNAL_ERROR: i64 = -32603;

/// Serves requests until the client closes the input stream and the calls in progress end. Tool
/// calls run side by side, except those that [`Needs`] puts in line.
pub fn serve(mut input: impl BufRead, output: impl Write + Send) -> io::Result<()> {
    let output = Mutex::new(output);
    let queue = Queue::default();
    thread::scope(|scope| {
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
            let message = match serde_json::from_slice::<Value>(&line) {
                Ok(message) => message,
                Err(err) => {
                    let error = format!("JSON inválido: {err}");
                    send(&output, &error_response(Value::Null, PARSE_ERROR, &error))?;
                    continue;
                }
            };
            let Some(needs) = tool_needs(&message) else {
                if let Some(reply) = handle_message(&message) {
                    send(&output, &reply)?;
                }
                continue;
            };
            let arrival = Instant::now();
            let turn = queue.enter(needs, browser::current_page());
            let output = &output;
            scope.spawn(move || {
                turn.wait();
                let reply = catch_unwind(AssertUnwindSafe(|| {
                    browser::on_page(turn.page(), || {
                        browser::arrived(arrival);
                        handle_message(&message)
                    })
                }))
                .unwrap_or_else(|_| {
                    let id = message.get("id").cloned().unwrap_or(Value::Null);
                    let error = "a ferramenta falhou por um erro interno do Kikito";
                    Some(error_response(id, INTERNAL_ERROR, error))
                });
                if let Some(reply) = reply {
                    // A client that no longer reads also closes the input, which ends the server.
                    let _ = send(output, &reply);
                }
            });
        }
    })
}

fn send(output: &Mutex<impl Write>, reply: &Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply)?;
    line.push(b'\n');
    let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
    output.write_all(&line)?;
    output.flush()
}

/// What the tool call in `message` touches, or `None` when it calls no tool.
fn tool_needs(message: &Value) -> Option<Needs> {
    let is_call = |message: &Value| message["method"] == "tools/call";
    if let Some(batch) = message.as_array() {
        return batch.iter().any(is_call).then(Needs::everything);
    }
    let params = &message["params"];
    is_call(message).then(|| {
        tools::needs(
            params["name"].as_str().unwrap_or_default(),
            &params["arguments"],
        )
    })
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
