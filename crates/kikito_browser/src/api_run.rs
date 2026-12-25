//! Runs a saved request the way the API tab does.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kikito_api::format::{redact_json_keys, redact_message, response_header, size};
use kikito_api::http::{self, ApiResponse};
use kikito_api::model::{
    Collection, Environment, HistoryEntry, HistorySource, HttpMethod, StoredRequest, VariableKind,
};
use kikito_api::secrets::is_secret_name;
use kikito_api::session::Session;
use kikito_api::variables::{ChainedValues, Scope, ValueSource, capture_chained};
use kikito_api::ws::{self, Event};
use kikito_api::{assertions, edit, graphql, storage};
use serde_json::{Value, json};

use crate::api::{collection_property, failure, project_property};
use crate::designs::project_folder;
use crate::tools::{MAX_OUTPUT_CHARS, ToolResult, flag, required_string, string_arg};

const DEFAULT_TIMEOUT_SECS: u64 = 60;
/// A conversation has no end of its own.
const DEFAULT_SOCKET_SECS: u64 = 10;
const MAX_WAITED_MESSAGES: usize = 200;
const MAX_TIMEOUT_SECS: u64 = 3600;
const DEFAULT_BODY_CHARS: usize = 20_000;
/// Left for the status, headers and assertions.
const MAX_BODY_CHARS: usize = MAX_OUTPUT_CHARS - 10_000;

pub(crate) fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "request": { "type": "string", "description": "Requisição salva: key de api_list, \"GET /rota\" ou nome." },
            "environment": { "type": "string", "description": "Ambiente. Padrão: o mesmo que a aba abre (Local, senão Base)." },
            "variables": {
                "type": "object",
                "additionalProperties": { "type": ["string", "number", "boolean"] },
                "description": "Valores só para esta execução, como {\"id\": 42}. Não são gravados.",
            },
            "clear_cookies": { "type": "boolean", "description": "true apaga antes os cookies guardados deste ambiente, para começar sem sessão." },
            "graphql_schema": { "type": "boolean", "description": "true não envia a requisição: lê o esquema GraphQL do endereço dela, com o mesmo login." },
            "messages": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Só para WS: mensagens a enviar, em ordem; JSON vai como texto. Padrão: o body da requisição.",
            },
            "wait_messages": { "type": "integer", "description": "Só para WS: quantas mensagens receber antes de desligar. Padrão: 1." },
            "timeout_secs": { "type": "integer", "description": "Padrão: 60, ou 10 para WS." },
            "max_body_chars": { "type": "integer", "description": "Quanto do corpo da resposta devolver. Padrão: 20000." },
            "collection": collection_property(),
            "project": project_property(),
        },
        "required": ["request"],
    })
}

struct LocalValues<'a> {
    secrets: ChainedValues,
    chained: ChainedValues,
    environment: &'a str,
}

impl ValueSource for LocalValues<'_> {
    fn secret(&self, environment_id: &str, name: &str) -> Option<String> {
        self.secrets.get(environment_id, name).cloned()
    }

    fn chained(&self, name: &str) -> Option<String> {
        self.chained.get(self.environment, name).cloned()
    }
}

fn scope(
    project: &Path,
    collection: &Collection,
    environment: &Environment,
    overrides: Option<&Value>,
) -> Result<Scope, String> {
    let values = LocalValues {
        secrets: storage::load_local_secrets(project),
        chained: storage::load_chained_values(project),
        environment: &environment.id,
    };
    let mut scope = Scope::build(collection.base_environment(), Some(environment), &values);
    for (name, value) in overrides.and_then(Value::as_object).into_iter().flatten() {
        let value = match value {
            Value::String(text) => text.clone(),
            Value::Number(_) | Value::Bool(_) => value.to_string(),
            Value::Null | Value::Array(_) | Value::Object(_) => {
                return Err(format!(
                    "variables.{name} precisa ser texto, número ou booleano"
                ));
            }
        };
        let is_secret = is_secret_name(name)
            || scope
                .get(name)
                .is_some_and(|known| known.kind == VariableKind::Secret);
        let kind = if is_secret {
            VariableKind::Secret
        } else {
            VariableKind::Manual
        };
        scope.set(name, value, kind);
    }
    Ok(scope)
}

pub(crate) fn run(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let wanted = required_string(arguments, "request")?;
    let collection = edit::open(&project, string_arg(arguments, "collection")).map_err(failure)?;
    let stored = edit::find_request(&collection, wanted).map_err(failure)?;
    let environment = match string_arg(arguments, "environment") {
        Some(name) => edit::find_environment(&collection, name).map_err(failure)?,
        None => collection
            .default_environment()
            .ok_or("a coleção não tem ambientes")?,
    };
    let mut scope = scope(
        &project,
        &collection,
        environment,
        arguments.get("variables"),
    )?;
    let reads_schema = flag(arguments, "graphql_schema");
    let prepared = if reads_schema {
        http::prepare(&graphql::schema_request(&stored.request), &scope)?
    } else {
        http::prepare(&stored.request, &scope)?
    };
    if !prepared.undefined.is_empty() {
        return Err(format!(
            "Nada foi enviado: faltam valores em «{}».\n- {}",
            environment.name,
            edit::explain_undefined(&collection, environment, &prepared.undefined).join("\n- ")
        ));
    }
    let number = |name: &str| arguments.get(name).and_then(Value::as_u64);
    let timeout = number("timeout_secs")
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .clamp(1, MAX_TIMEOUT_SECS);
    let body_chars = number("max_body_chars")
        .and_then(|chars| usize::try_from(chars).ok())
        .unwrap_or(DEFAULT_BODY_CHARS)
        .min(MAX_BODY_CHARS);
    let sent = format!(
        "{} {}",
        prepared.method.as_str(),
        scope.redact(&prepared.url)
    );
    let session = Session::new(project.clone(), &collection.slug, &environment.id);
    if flag(arguments, "clear_cookies") {
        session.clear_cookies()?;
    }
    if stored.request.method == HttpMethod::Ws {
        let messages = messages(arguments, stored, &scope)?;
        let wanted = number("wait_messages")
            .and_then(|wanted| usize::try_from(wanted).ok())
            .unwrap_or(1)
            .min(MAX_WAITED_MESSAGES);
        let timeout = number("timeout_secs")
            .unwrap_or(DEFAULT_SOCKET_SECS)
            .clamp(1, MAX_TIMEOUT_SECS);
        let started = Instant::now();
        let events = futures::executor::block_on(ws::exchange(
            session,
            stored.request.auth.clone(),
            scope.clone(),
            prepared,
            messages,
            wanted,
            Duration::from_secs(timeout),
        ));
        let (opened, conversation) = transcript(&events, &mut scope);
        let mut entry = history_entry(stored, environment, &Err(String::new()));
        entry.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        (entry.status, entry.error) = if opened {
            (Some(101), None)
        } else {
            (None, Some(conversation.clone()))
        };
        let note = storage::append_history(&project, entry)
            .err()
            .map(|error| format!("\no histórico não foi gravado: {error:#}"))
            .unwrap_or_default();
        let conversation = cut(&conversation, body_chars);
        let text = format!("{sent}{note}\n\n{conversation}");
        return if opened { Ok(text) } else { Err(text) };
    }
    let exchange = futures::executor::block_on(session.send(
        &stored.request.auth,
        &scope,
        prepared,
        Duration::from_secs(timeout),
    ));
    exchange.hidden.iter().for_each(|value| scope.hide(value));
    let cookies_sent = cookie_names(exchange.prepared.header("cookie").unwrap_or_default());
    let result = exchange.result;
    if reads_schema {
        let schema = result
            .and_then(|response| graphql::read_schema(&response))
            .map_err(|error| format!("{sent}\n{}", scope.redact(&error)))?;
        let types = schema.types;
        let text = cut(&scope.redact(&schema.text), body_chars);
        return Ok(format!("{sent}\nEsquema GraphQL, {types} tipos:\n\n{text}"));
    }
    let mut notes = Vec::new();
    if let Err(error) =
        storage::append_history(&project, history_entry(stored, environment, &result))
    {
        notes.push(format!("o histórico não foi gravado: {error:#}"));
    }
    let response = result.map_err(|error| format!("{sent}\n{}", scope.redact(&error)))?;
    let captured = capture(
        &project,
        &collection,
        stored,
        environment,
        &response,
        &mut notes,
    );
    let checks: Vec<Value> = assertions::evaluate(&stored.request.tests, &response)
        .into_iter()
        .map(|check| {
            let mut result = json!({ "test": check.label, "passed": check.passed });
            if let Some(detail) = check.detail {
                result["detail"] = json!(scope.redact(&detail));
            }
            result
        })
        .collect();
    let headers: Vec<String> = response
        .headers
        .iter()
        .map(|(name, value)| format!("{name}: {}", response_header(name, value, &scope)))
        .collect();
    let summary = json!({
        "request": sent,
        "environment": environment.name,
        "status": response.status_line(),
        "elapsed_ms": response.elapsed_ms,
        "redirects": response.redirects.len(),
        "cookies_sent": cookies_sent,
        "tests": checks,
        "captured_variables": captured,
        "notes": notes,
        "headers": headers,
    });
    let summary = serde_json::to_string_pretty(&summary).map_err(|error| error.to_string())?;
    Ok(format!(
        "{summary}\n\n{}",
        body_text(&response, &scope, body_chars)
    ))
}

fn messages(
    arguments: &Value,
    stored: &StoredRequest,
    scope: &Scope,
) -> Result<Vec<String>, String> {
    let texts: Vec<String> = match arguments.get("messages") {
        None | Some(Value::Null) => {
            // Without a message in the request it only listens.
            return Ok(ws::message(&stored.request, scope).into_iter().collect());
        }
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::Array(_)
                | Value::Object(_) => item.to_string(),
            })
            .collect(),
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
            return Err("messages precisa ser uma lista".to_owned());
        }
    };
    Ok(texts
        .iter()
        .map(|text| scope.substitute(text).text)
        .collect())
}

/// Whether it connected, and a line per event without the values that must not be shown.
fn transcript(events: &[Event], scope: &mut Scope) -> (bool, String) {
    let mut opened = false;
    let mut lines = Vec::new();
    for event in events {
        let line = match event {
            Event::Opened { hidden } => {
                opened = true;
                hidden.iter().for_each(|value| scope.hide(value));
                "· conectado".to_owned()
            }
            Event::Sent(payload) => format!("↑ {}", redact_message(&payload.text)),
            Event::Received(payload) => format!("↓ {}", redact_message(&payload.text)),
            Event::Closed(reason) => format!("· {reason}"),
            Event::Failed(reason) => format!("! {reason}"),
        };
        lines.push(scope.redact(&line));
    }
    (opened, lines.join("\n"))
}

fn cookie_names(header: &str) -> Vec<&str> {
    header
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, _)| name.trim())
        .collect()
}

fn history_entry(
    stored: &StoredRequest,
    environment: &Environment,
    result: &Result<ApiResponse, String>,
) -> HistoryEntry {
    HistoryEntry {
        method: stored.request.method,
        url: stored.request.url.clone(),
        status: result.as_ref().ok().map(|response| response.status),
        error: result.as_ref().err().cloned(),
        elapsed_ms: result.as_ref().map_or(0, |response| response.elapsed_ms),
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64),
        environment: environment.name.clone(),
        request: Some(stored.reference.key()),
        source: HistorySource::Agent,
    }
}

/// Stores the variables this response feeds and returns their names.
fn capture(
    project: &Path,
    collection: &Collection,
    stored: &StoredRequest,
    environment: &Environment,
    response: &ApiResponse,
    notes: &mut Vec<String>,
) -> Vec<String> {
    let Some(json) = response.json() else {
        return Vec::new();
    };
    let layers: Vec<&Environment> = collection
        .base_environment()
        .into_iter()
        .chain([environment])
        .collect();
    let captured = capture_chained(&layers, &stored.reference.key(), &json);
    if captured.is_empty() {
        return Vec::new();
    }
    let mut names: Vec<String> = captured.iter().map(|(name, _)| name.clone()).collect();
    names.dedup();
    if let Err(error) = storage::save_captured(project, &environment.id, captured) {
        notes.push(format!(
            "as variáveis capturadas não foram gravadas: {error:#}"
        ));
    }
    names
}

fn body_text(response: &ApiResponse, scope: &Scope, limit: usize) -> String {
    if response.is_binary() {
        return format!(
            "[corpo binário: {}, {}]",
            size(response.body.len()),
            response.content_type()
        );
    }
    // Secrets go before the cut, which could leave part of one.
    let text = response.text();
    let parsed = |text: &str| serde_json::from_str::<Value>(text).ok();
    let without_keys = redact_json_keys(&text);
    // Masking sorts the fields; a body with nothing to mask stays as it came.
    let text = if parsed(&without_keys) == parsed(&text) {
        scope.redact(&text)
    } else {
        scope.redact(&without_keys)
    };
    cut(&text, limit)
}

fn cut(text: &str, limit: usize) -> String {
    let total = text.chars().count();
    if total <= limit {
        return text.to_owned();
    }
    let start: String = text.chars().take(limit).collect();
    format!(
        "{start}\n[… corpo cortado: {limit} de {total} caracteres; aumente max_body_chars para ver mais]"
    )
}

#[cfg(test)]
#[path = "api_run_tests.rs"]
mod tests;
