//! Tools that read the collections of the Kikito API tab (`<project>/.kikito/api`) and a plain
//! HTTP sender. The ones that write are in `api_edit`, and the one that runs in `api_run`.

use std::error::Error;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use kikito_api::model::{Collection, VariableKind};
use kikito_api::routes::route_key;
use kikito_api::{edit, storage};
use serde_json::{Value, json};

use crate::designs::project_folder;
use crate::tools::{ToolResult, required_string, string_arg, truncate_output};

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const MAX_TIMEOUT_SECS: u64 = 3600;
const MAX_LISTED_REQUESTS: usize = 400;
pub(crate) const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

pub(crate) fn project_property() -> Value {
    json!({
        "type": "string",
        "description": "Pasta do projeto. Padrão: o projeto do diretório onde o agente foi aberto.",
    })
}

pub(crate) fn collection_property() -> Value {
    json!({
        "type": "string",
        "description": "Nome ou slug da coleção. Só é preciso quando o projeto tem mais de uma.",
    })
}

pub(crate) fn list_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "project": project_property(),
            "collection": collection_property(),
            "folder": { "type": "string", "description": "Só as requisições desta pasta e das de dentro dela." },
            "search": { "type": "string", "description": "Só as requisições com este texto no nome, na URL ou na key." },
        },
    })
}

pub(crate) fn read_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "project": project_property(),
            "collection": collection_property(),
            "request": { "type": "string", "description": "Requisição a ler: key (pasta/arquivo), \"GET /rota\" ou nome." },
            "path": { "type": "string", "description": "Em vez de request: caminho de um arquivo relativo a .kikito/api." },
        },
    })
}

pub(crate) fn request_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "method": { "type": "string", "description": "GET, POST, PUT, PATCH, DELETE… (padrão: GET)." },
            "url": { "type": "string", "description": "Endereço completo, como http://localhost:5000/clientes." },
            "headers": {
                "type": "object",
                "description": "Cabeçalhos: {\"Accept\": \"application/json\"}.",
                "additionalProperties": { "type": ["string", "number", "boolean"] },
            },
            "body": { "type": "string", "description": "Corpo bruto (JSON já serializado, por exemplo)." },
            "timeout_secs": { "type": "integer", "description": "Padrão: 30." },
        },
        "required": ["url"],
    })
}

pub(crate) fn failure(error: anyhow::Error) -> String {
    format!("{error:#}")
}

pub(crate) fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value).map_err(|err| err.to_string())
}

/// For a project with nothing in the API tab yet: everything an agent needs to go on from here.
const NEXT_STEP: &str = "O projeto ainda não tem coleção. Se ele tiver OpenAPI, Swagger ou uma \
exportação do Postman ou do Insomnia, chame api_import. Senão, leia as rotas no código do projeto \
e chame api_save com todas de uma vez, como em example. O passo a passo, com login, token e \
ambientes, está em kikito_guia({\"topico\":\"api\"}). As ferramentas criam a pasta e gravam no \
formato certo: não procure o formato no disco nem escreva arquivos à mão.";

pub(crate) fn list(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let known = storage::list_collections(&project).map_err(failure)?;
    if known.is_empty() {
        return pretty(&json!({
            "project": project,
            "collections": [],
            "next_step": NEXT_STEP,
            "example": {
                "tool": "api_save",
                "arguments": {
                    "environments": [
                        { "name": "Base", "variables": [{ "name": "baseUrl", "value": "http://localhost:5000" }] },
                    ],
                    "requests": [
                        { "folder": "Clientes", "name": "Buscar cliente", "method": "GET", "url": "/clientes/{id}" },
                        { "folder": "Clientes", "name": "Criar cliente", "method": "POST", "url": "/clientes", "body": { "nome": "Ana" } },
                    ],
                },
            },
        }));
    }
    let wanted: Vec<String> = match string_arg(arguments, "collection") {
        Some(wanted) => vec![edit::open(&project, Some(wanted)).map_err(failure)?.slug],
        None => known.into_iter().map(|info| info.slug).collect(),
    };
    let folder = string_arg(arguments, "folder");
    let search = string_arg(arguments, "search").map(str::to_lowercase);
    let secrets = storage::load_local_secrets(&project);
    let mut room = MAX_LISTED_REQUESTS;
    let mut collections = Vec::new();
    for slug in wanted {
        let collection = match edit::open(&project, Some(&slug)) {
            Ok(collection) => collection,
            Err(error) => {
                collections.push(json!({ "slug": slug, "error": failure(error) }));
                continue;
            }
        };
        let inside = match folder {
            Some(folder) => match edit::find_folder(&collection, folder) {
                Some(folder) => folder.path.clone(),
                None => continue,
            },
            None => String::new(),
        };
        let requests = matching_requests(&collection, &inside, search.as_deref());
        let total = requests.len();
        let shown: Vec<Value> = requests.into_iter().take(room).collect();
        room -= shown.len();
        let environments: Vec<Value> = collection
            .environments
            .iter()
            .map(|environment| {
                let variables: Vec<Value> = environment
                    .variables
                    .iter()
                    .map(|variable| match variable.kind() {
                        VariableKind::Manual => {
                            json!({ "name": variable.name, "value": variable.value })
                        }
                        VariableKind::Secret => json!({
                            "name": variable.name,
                            "secret": true,
                            "has_local_value": secrets.get(&environment.id, &variable.name).is_some(),
                        }),
                        VariableKind::Chained => {
                            json!({ "name": variable.name, "from": variable.from })
                        }
                    })
                    .collect();
                json!({ "name": environment.name, "variables": variables })
            })
            .collect();
        let problems: Vec<String> = storage::unreadable_files(&project, &collection.slug)
            .into_iter()
            .map(|(file, reason)| format!("{file}: {reason}"))
            .collect();
        collections.push(json!({
            "name": collection.name,
            "slug": collection.slug,
            "folders": collection.folders.iter()
                .filter(|folder| !folder.path.is_empty())
                .map(|folder| json!({ "path": folder.path, "name": folder.name }))
                .collect::<Vec<_>>(),
            "requests": shown,
            "requests_omitted": total - shown.len(),
            "environments": environments,
            "unreadable_files": problems,
        }));
    }
    if collections.is_empty() {
        return Err("nenhuma coleção tem essa pasta; veja as pastas em api_list sem folder".into());
    }
    let mut result = json!({ "project": project, "collections": collections });
    if room == 0 {
        result["hint"] = json!("Lista cortada: use folder ou search para ver o resto.");
    }
    pretty(&result)
}

fn matching_requests(collection: &Collection, folder: &str, search: Option<&str>) -> Vec<Value> {
    collection
        .requests()
        .filter(|stored| {
            folder.is_empty()
                || stored.reference.folder == folder
                || stored
                    .reference
                    .folder
                    .strip_prefix(folder)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .map(|stored| {
            let request = &stored.request;
            (
                stored.reference.key(),
                format!("{} {}", request.method.as_str(), request.url),
                request.name.clone(),
                route_key(request.method, &request.url),
            )
        })
        .filter(|(key, route, name, normalized)| {
            search.is_none_or(|search| {
                [key, route, name, normalized]
                    .iter()
                    .any(|text| text.to_lowercase().contains(search))
            })
        })
        .map(|(key, route, name, _)| json!({ "key": key, "route": route, "name": name }))
        .collect()
}

pub(crate) fn read(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let root = storage::api_root(&project);
    let relative = match (
        string_arg(arguments, "path"),
        string_arg(arguments, "request"),
    ) {
        (Some(path), _) => path.to_owned(),
        (None, Some(request)) => {
            let collection =
                edit::open(&project, string_arg(arguments, "collection")).map_err(failure)?;
            let stored = edit::find_request(&collection, request).map_err(failure)?;
            format!("{}/{}", collection.slug, stored.reference.relative_path())
        }
        (None, None) => return Err("informe request (ou path) para dizer o que ler".to_owned()),
    };
    let relative = Path::new(&relative);
    let failure = |err: io::Error| format!("não foi possível ler {}: {err}", relative.display());
    let path = is_contained(relative)
        .then(|| resolve_inside(&root, relative))
        .transpose()
        .map_err(failure)?
        .flatten()
        .ok_or("o caminho precisa ser relativo e ficar dentro de .kikito/api")?;
    if is_private(&root, &path) {
        return Err(
            "os valores guardados em .local são pessoais e não podem ser lidos; api_run os usa \
             sem mostrá-los"
                .to_owned(),
        );
    }
    fs::read_to_string(path)
        .map(truncate_output)
        .map_err(failure)
}

/// Whether `path`, already resolved, is a personal file other than the history.
fn is_private(root: &Path, path: &Path) -> bool {
    let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    path.strip_prefix(&root).is_ok_and(|relative| {
        let mut parts = relative.components().map(Component::as_os_str);
        parts
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case(".local"))
            && parts.next().is_none_or(|file| file != "history.json")
    })
}

/// The real path of `relative` in `root`, or `None` when a link takes it out of `root`.
fn resolve_inside(root: &Path, relative: &Path) -> io::Result<Option<PathBuf>> {
    let root = fs::canonicalize(root)?;
    let path = fs::canonicalize(root.join(relative))?;
    Ok(path.starts_with(&root).then_some(path))
}

/// Whether `path` is relative and never climbs out of the directory it is joined to.
pub(crate) fn is_contained(path: &Path) -> bool {
    path.components()
        .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn header_value(name: &str, value: &Value) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => Err(format!(
            "valor inválido no cabeçalho {name}: use texto, número ou booleano"
        )),
    }
}

/// Reads at most `limit` bytes of `body`, and whether there was more.
pub(crate) fn read_limited(body: impl Read, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::new();
    body.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    let truncated = bytes.len() > limit;
    bytes.truncate(limit);
    Ok((bytes, truncated))
}

fn decode_body(bytes: &[u8], content_type: &str) -> String {
    let content_type = content_type.to_ascii_lowercase();
    let latin1 = ["iso-8859-1", "latin1", "windows-1252"]
        .iter()
        .any(|charset| content_type.contains(charset));
    if latin1 {
        bytes.iter().copied().map(char::from).collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// `reqwest` keeps the reason, such as a refused connection, only in the error's sources.
pub(crate) fn describe_error(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    while let Some(inner) = source {
        message.push_str(": ");
        message.push_str(&inner.to_string());
        source = inner.source();
    }
    message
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
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .min(MAX_TIMEOUT_SECS);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(|err| err.to_string())?;
    let mut builder = client.request(method, url);
    if let Some(headers) = arguments.get("headers").and_then(Value::as_object) {
        for (name, value) in headers {
            builder = builder.header(name.as_str(), header_value(name, value)?);
        }
    }
    if let Some(body) = string_arg(arguments, "body") {
        builder = builder.body(body.to_owned());
    }
    let started = std::time::Instant::now();
    let response = builder
        .send()
        .map_err(|err| format!("falha na requisição: {}", describe_error(&err)))?;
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
    let content_type = headers
        .get("content-type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let (body, truncated) = read_limited(response, MAX_BODY_BYTES)
        .map_err(|err| format!("falha ao ler a resposta: {err}"))?;
    let mut body = decode_body(&body, &content_type);
    if truncated {
        body.push_str(&format!(
            "\n[… resposta cortada nos primeiros {} MiB]",
            MAX_BODY_BYTES / (1024 * 1024)
        ));
    }
    let summary = serde_json::to_string_pretty(&json!({
        "status": status.as_u16(),
        "elapsed_ms": elapsed_ms,
        "headers": headers,
    }))
    .map_err(|err| err.to_string())?;
    Ok(truncate_output(format!("{summary}\n\n{body}")))
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
