//! Postman Collection v2.1 import and export.

use std::collections::HashSet;

use anyhow::{Result, anyhow};
use serde_json::{Map, Value, json};

use super::http::parse_key_values;
use super::model::{
    ApiRequest, BodyKind, Collection, Folder, HttpMethod, KeyValue, RequestAuth, RequestBody,
    RequestRef, StoredRequest, Variable,
};
use super::storage::slugify;

const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

/// Requests, folders and collection variables read from a Postman export.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Imported {
    pub(crate) name: String,
    /// `(folder names from the root, request)`.
    pub(crate) requests: Vec<(Vec<String>, ApiRequest)>,
    pub(crate) variables: Vec<Variable>,
}

pub(crate) fn import(text: &str) -> Result<Imported> {
    let root: Value =
        serde_json::from_str(text).map_err(|error| anyhow!("JSON inválido: {error}"))?;
    let info = root
        .get("info")
        .ok_or_else(|| anyhow!("não parece uma coleção do Postman (falta \"info\")"))?;
    let name = info
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Coleção importada")
        .to_owned();
    let mut imported = Imported {
        name,
        ..Default::default()
    };
    if let Some(items) = root.get("item").and_then(Value::as_array) {
        walk_items(items, &mut Vec::new(), &mut imported.requests);
    }
    if let Some(variables) = root.get("variable").and_then(Value::as_array) {
        imported.variables = variables
            .iter()
            .filter_map(|variable| {
                let name = variable.get("key").and_then(Value::as_str)?;
                Some(Variable {
                    name: name.to_owned(),
                    value: value_text(variable.get("value")),
                    ..Default::default()
                })
            })
            .collect();
    }
    Ok(imported)
}

fn walk_items(items: &[Value], path: &mut Vec<String>, out: &mut Vec<(Vec<String>, ApiRequest)>) {
    for (index, item) in items.iter().enumerate() {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Sem nome")
            .to_owned();
        if let Some(children) = item.get("item").and_then(Value::as_array) {
            path.push(name);
            walk_items(children, path, out);
            path.pop();
        } else if let Some(request) = item.get("request") {
            let mut parsed = parse_request(&name, request);
            parsed.seq = Some(index as i32 + 1);
            out.push((path.clone(), parsed));
        }
    }
}

fn parse_request(name: &str, request: &Value) -> ApiRequest {
    let mut parsed = ApiRequest {
        name: name.to_owned(),
        ..Default::default()
    };
    // A request may be just a URL string.
    if let Some(url) = request.as_str() {
        parsed.url = url.to_owned();
        return parsed;
    }
    parsed.method = request
        .get("method")
        .and_then(Value::as_str)
        .and_then(HttpMethod::parse)
        .unwrap_or_default();
    match request.get("url") {
        Some(Value::String(raw)) => parsed.url = raw.clone(),
        Some(url @ Value::Object(_)) => {
            let raw = url.get("raw").and_then(Value::as_str).unwrap_or_default();
            match url.get("query").and_then(Value::as_array) {
                Some(query) if !query.is_empty() => {
                    parsed.url = raw.split('?').next().unwrap_or(raw).to_owned();
                    parsed.params = key_values(query);
                }
                Some(_) | None => parsed.url = raw.to_owned(),
            }
        }
        Some(_) | None => {}
    }
    if let Some(headers) = request.get("header").and_then(Value::as_array) {
        parsed.headers = key_values(headers);
    }
    if let Some(body) = request.get("body") {
        parsed.body = parse_body(body);
    }
    if let Some(auth) = request.get("auth") {
        parsed.auth = parse_auth(auth);
    }
    parsed
}

fn key_values(values: &[Value]) -> Vec<KeyValue> {
    values
        .iter()
        .filter_map(|entry| {
            let name = entry.get("key").and_then(Value::as_str)?;
            Some(KeyValue {
                name: name.to_owned(),
                value: value_text(entry.get("value")),
                enabled: !entry
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect()
}

fn value_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn parse_body(body: &Value) -> RequestBody {
    match body.get("mode").and_then(Value::as_str) {
        Some("raw") => {
            let content = body
                .get("raw")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let language = body
                .pointer("/options/raw/language")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let looks_json = language == "json"
                || serde_json::from_str::<Value>(&content)
                    .is_ok_and(|value| value.is_object() || value.is_array());
            RequestBody {
                kind: if looks_json {
                    BodyKind::Json
                } else {
                    BodyKind::Text
                },
                content,
            }
        }
        Some("urlencoded") => {
            let fields = body
                .get("urlencoded")
                .and_then(Value::as_array)
                .map(|fields| key_values(fields))
                .unwrap_or_default();
            RequestBody {
                kind: BodyKind::Form,
                content: fields
                    .iter()
                    .map(|field| {
                        let prefix = if field.enabled { "" } else { "# " };
                        format!("{prefix}{}={}", field.name, field.value)
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            }
        }
        Some(_) | None => RequestBody::default(),
    }
}

fn auth_field(auth: &Value, kind: &str, key: &str) -> String {
    auth.get(kind)
        .and_then(Value::as_array)
        .and_then(|fields| {
            fields
                .iter()
                .find(|field| field.get("key").and_then(Value::as_str) == Some(key))
        })
        .map(|field| value_text(field.get("value")))
        .unwrap_or_default()
}

fn parse_auth(auth: &Value) -> RequestAuth {
    match auth.get("type").and_then(Value::as_str) {
        Some("bearer") => RequestAuth::Bearer {
            token: auth_field(auth, "bearer", "token"),
        },
        Some("basic") => RequestAuth::Basic {
            username: auth_field(auth, "basic", "username"),
            password: auth_field(auth, "basic", "password"),
        },
        Some(_) | None => RequestAuth::None,
    }
}

/// Adds the imported requests to `collection` without overwriting existing files, and the
/// imported variables to Base when Base does not define them yet.
pub(crate) fn merge(collection: &Collection, imported: Imported) -> Collection {
    let mut merged = collection.clone();
    let mut taken: HashSet<RequestRef> = merged
        .folders
        .iter()
        .flat_map(|folder| {
            folder
                .requests
                .iter()
                .map(|stored| stored.reference.clone())
        })
        .collect();
    for (folder_names, request) in imported.requests {
        let mut path = String::new();
        let mut display = String::new();
        for name in &folder_names {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(&slugify(name));
            display = name.clone();
        }
        let base = slugify(&request.name);
        let file = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|candidate| {
                candidate != "collection"
                    && candidate != "folder"
                    && !taken.contains(&RequestRef::new(path.clone(), candidate.clone()))
            })
            .unwrap_or(base);
        let reference = RequestRef::new(path.clone(), file);
        taken.insert(reference.clone());
        let folder = match merged
            .folders
            .iter_mut()
            .position(|folder| folder.path == path)
        {
            Some(index) => &mut merged.folders[index],
            None => {
                merged.folders.push(Folder {
                    path: path.clone(),
                    name: display,
                    requests: Vec::new(),
                });
                merged.folders.last_mut().expect("just pushed")
            }
        };
        folder.requests.push(StoredRequest { reference, request });
    }
    if let Some(base) = merged.environments.iter_mut().find(|env| env.is_base()) {
        for variable in imported.variables {
            if base.variable(&variable.name).is_none() {
                base.variables.push(variable);
            }
        }
    }
    merged
}

pub(crate) fn export(collection: &Collection) -> String {
    let mut root_items: Vec<Value> = Vec::new();
    for folder in &collection.folders {
        let items: Vec<Value> = folder
            .requests
            .iter()
            .map(|stored| export_request(&stored.request))
            .collect();
        if folder.path.is_empty() {
            root_items.extend(items);
            continue;
        }
        // Nested folders are flattened to their full display path; Postman shows them as siblings.
        let name = if folder.name.is_empty() {
            folder.path.clone()
        } else {
            folder.name.clone()
        };
        root_items.push(json!({ "name": name, "item": items }));
    }
    let variables: Vec<Value> = collection
        .base_environment()
        .map(|base| {
            base.variables
                .iter()
                .filter(|variable| !variable.secret)
                .map(|variable| json!({ "key": variable.name, "value": variable.value }))
                .collect()
        })
        .unwrap_or_default();
    let document = json!({
        "info": { "name": collection.name, "schema": SCHEMA },
        "item": root_items,
        "variable": variables,
    });
    serde_json::to_string_pretty(&document).unwrap_or_default()
}

fn export_key_values(values: &[KeyValue]) -> Vec<Value> {
    values
        .iter()
        .map(|value| {
            let mut entry = Map::new();
            entry.insert("key".to_owned(), Value::String(value.name.clone()));
            entry.insert("value".to_owned(), Value::String(value.value.clone()));
            if !value.enabled {
                entry.insert("disabled".to_owned(), Value::Bool(true));
            }
            Value::Object(entry)
        })
        .collect()
}

fn export_request(request: &ApiRequest) -> Value {
    let mut raw = request.url.clone();
    let enabled: Vec<String> = request
        .params
        .iter()
        .filter(|param| param.enabled)
        .map(|param| format!("{}={}", param.name, param.value))
        .collect();
    if !enabled.is_empty() {
        raw.push(if raw.contains('?') { '&' } else { '?' });
        raw.push_str(&enabled.join("&"));
    }
    let mut body = Map::new();
    match request.body.kind {
        BodyKind::None => {}
        BodyKind::Json => {
            body.insert("mode".to_owned(), json!("raw"));
            body.insert("raw".to_owned(), json!(request.body.content));
            body.insert(
                "options".to_owned(),
                json!({ "raw": { "language": "json" } }),
            );
        }
        BodyKind::Text => {
            body.insert("mode".to_owned(), json!("raw"));
            body.insert("raw".to_owned(), json!(request.body.content));
        }
        BodyKind::Form => {
            body.insert("mode".to_owned(), json!("urlencoded"));
            body.insert(
                "urlencoded".to_owned(),
                Value::Array(export_key_values(&parse_key_values(
                    &request.body.content,
                    '=',
                ))),
            );
        }
    }
    let auth = match &request.auth {
        RequestAuth::None => Value::Null,
        RequestAuth::Bearer { token } => json!({
            "type": "bearer",
            "bearer": [{ "key": "token", "value": token, "type": "string" }],
        }),
        RequestAuth::Basic { username, password } => json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": username, "type": "string" },
                { "key": "password", "value": password, "type": "string" },
            ],
        }),
    };
    let mut request_value = Map::new();
    request_value.insert("method".to_owned(), json!(request.method.as_str()));
    request_value.insert(
        "header".to_owned(),
        Value::Array(export_key_values(&request.headers)),
    );
    request_value.insert(
        "url".to_owned(),
        json!({ "raw": raw, "query": export_key_values(&request.params) }),
    );
    if !body.is_empty() {
        request_value.insert("body".to_owned(), Value::Object(body));
    }
    if !auth.is_null() {
        request_value.insert("auth".to_owned(), auth);
    }
    json!({ "name": request.name, "request": Value::Object(request_value) })
}

#[cfg(test)]
#[path = "postman_tests.rs"]
mod tests;
