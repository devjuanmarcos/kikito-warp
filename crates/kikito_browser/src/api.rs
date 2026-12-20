//! Tools over the Kikito API client: the collections it saves in `<project>/.kikito/api` and a
//! plain HTTP sender to run them.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::tools::{ToolResult, required_string, string_arg, truncate_output};

const API_DIR: [&str; 2] = [".kikito", "api"];
const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MAX_LISTED_FILES: usize = 2_000;

fn project_property() -> Value {
    json!({
        "type": "string",
        "description": "Pasta do projeto. Padrão: o diretório onde o agente foi aberto.",
    })
}

pub(crate) fn project_schema() -> Value {
    json!({ "type": "object", "properties": { "project": project_property() } })
}

pub(crate) fn read_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "project": project_property(),
            "path": { "type": "string", "description": "Caminho relativo a .kikito/api." },
        },
        "required": ["path"],
    })
}

pub(crate) fn request_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "method": { "type": "string", "description": "GET, POST, PUT, PATCH, DELETE… (padrão: GET)." },
            "url": { "type": "string" },
            "headers": { "type": "object", "additionalProperties": { "type": "string" } },
            "body": { "type": "string", "description": "Corpo bruto (JSON já serializado, por exemplo)." },
            "timeout_secs": { "type": "integer", "description": "Padrão: 30." },
        },
        "required": ["url"],
    })
}

fn api_root(arguments: &Value) -> Result<PathBuf, String> {
    let project = match string_arg(arguments, "project") {
        Some(project) => PathBuf::from(project),
        None => {
            std::env::current_dir().map_err(|err| format!("diretório atual inválido: {err}"))?
        }
    };
    let root = API_DIR
        .iter()
        .fold(project.clone(), |path, part| path.join(part));
    if !root.is_dir() {
        return Err(format!(
            "{} não tem coleções de API do Kikito (pasta .kikito/api ausente).",
            project.display()
        ));
    }
    Ok(root)
}

pub(crate) fn list(arguments: &Value) -> ToolResult {
    let root = api_root(arguments)?;
    let mut files = Vec::new();
    collect_files(&root, &root, &mut files);
    files.sort();
    let truncated = files.len() > MAX_LISTED_FILES;
    files.truncate(MAX_LISTED_FILES);
    serde_json::to_string_pretty(&json!({
        "root": root,
        "files": files,
        "truncated": truncated,
    }))
    .map_err(|err| err.to_string())
}

fn collect_files(root: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, files);
        } else if let Ok(relative) = path.strip_prefix(root) {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

pub(crate) fn read(arguments: &Value) -> ToolResult {
    let root = api_root(arguments)?;
    let relative = Path::new(required_string(arguments, "path")?);
    if !is_contained(relative) {
        return Err("o caminho precisa ser relativo e ficar dentro de .kikito/api".to_owned());
    }
    fs::read_to_string(root.join(relative))
        .map(truncate_output)
        .map_err(|err| format!("não foi possível ler {}: {err}", relative.display()))
}

/// Whether `path` is relative and never climbs out of the directory it is joined to.
pub(crate) fn is_contained(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

pub(crate) fn request(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let method = string_arg(arguments, "method")
        .unwrap_or("GET")
        .to_uppercase();
    let method = reqwest::Method::from_bytes(method.as_bytes())
        .map_err(|_| format!("método HTTP inválido: {method}"))?;
    let timeout = arguments
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_SECS);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|err| err.to_string())?;
    let mut builder = client.request(method, url);
    if let Some(headers) = arguments.get("headers").and_then(Value::as_object) {
        for (name, value) in headers {
            if let Some(value) = value.as_str() {
                builder = builder.header(name.as_str(), value);
            }
        }
    }
    if let Some(body) = string_arg(arguments, "body") {
        builder = builder.body(body.to_owned());
    }
    let started = std::time::Instant::now();
    let response = builder
        .send()
        .map_err(|err| format!("falha na requisição: {err}"))?;
    let elapsed_ms = started.elapsed().as_millis();
    let status = response.status();
    let headers: serde_json::Map<String, Value> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.to_string(),
                Value::String(String::from_utf8_lossy(value.as_bytes()).into_owned()),
            )
        })
        .collect();
    let body = response
        .text()
        .map_err(|err| format!("falha ao ler a resposta: {err}"))?;
    let summary = serde_json::to_string_pretty(&json!({
        "status": status.as_u16(),
        "elapsed_ms": elapsed_ms,
        "headers": headers,
    }))
    .map_err(|err| err.to_string())?;
    Ok(truncate_output(format!("{summary}\n\n{body}")))
}
