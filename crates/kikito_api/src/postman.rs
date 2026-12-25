//! Postman Collection v2.1 import and export.

use std::collections::{BTreeMap, HashSet};

use anyhow::{Result, anyhow};
use serde_json::{Map, Value, json};

use super::http::{is_credential_header, parse_key_values};
use super::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, BodyKind, Collection, ENVIRONMENT_COLORS, Environment, Folder,
    HttpMethod, KeyValue, OAuth2ClientAuth, OAuth2Config, OAuth2Grant, RequestAuth, RequestBody,
    RequestRef, StoredRequest, Variable,
};
use super::oauth::is_loopback_redirect;
use super::storage::{ENVIRONMENTS_DIR, file_stem, is_reserved, slugify};
use super::variables::{Segment, referenced_names, segments};

const SCHEMA: &str = "https://schema.getpostman.com/json/collection/v2.1.0/collection.json";

/// Requests, folders and variables read from another tool's file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub name: String,
    /// `(folder names from the root, request)`.
    pub requests: Vec<(Vec<String>, ApiRequest)>,
    /// Secret ones still carry their value: see [`take_secrets`].
    pub variables: Vec<Variable>,
    /// Besides Base, which gets `variables`.
    pub environments: Vec<ImportedEnvironment>,
    /// What this client has no equivalent for, with how many times it appears.
    pub skipped: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportedEnvironment {
    pub name: String,
    pub variables: Vec<Variable>,
}

/// A secret taken out of an imported document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedSecret {
    /// Id of the environment that has the variable, once merged.
    pub environment: String,
    pub name: String,
    pub value: String,
}

impl Imported {
    pub(crate) fn skip(&mut self, what: impl Into<String>) {
        *self.skipped.entry(what.into()).or_default() += 1;
    }

    /// "scripts (2), autenticação oauth2 (1)", or `None` when everything was imported.
    pub fn skipped_summary(&self) -> Option<String> {
        let items: Vec<String> = self
            .skipped
            .iter()
            .map(|(what, count)| format!("{what} ({count})"))
            .collect();
        (!items.is_empty()).then(|| items.join(", "))
    }
}

pub fn import(text: &str) -> Result<Imported> {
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
    count_scripts(&root, &mut imported);
    if let Some(items) = root.get("item").and_then(Value::as_array) {
        walk_items(items, &mut Vec::new(), own_auth(&root), &mut imported);
    }
    if let Some(variables) = root.get("variable").and_then(Value::as_array) {
        imported.variables = variables
            .iter()
            .filter_map(|variable| {
                let name = variable.get("key").and_then(Value::as_str)?;
                Some(Variable {
                    name: name.to_owned(),
                    value: value_text(variable.get("value")),
                    secret: variable.get("type").and_then(Value::as_str) == Some("secret"),
                    ..Default::default()
                })
            })
            .collect();
    }
    Ok(imported)
}

/// The authentication written in `item`, or `None` when it uses its parent's.
fn own_auth(item: &Value) -> Option<&Value> {
    item.get("auth").filter(|auth| {
        auth.get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind != "inherit")
    })
}

fn has_items(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_array)
        .is_some_and(|items| !items.is_empty())
}

fn count_scripts(item: &Value, imported: &mut Imported) {
    let events = item.get("event").and_then(Value::as_array);
    for event in events.into_iter().flatten() {
        let has_code = match event.pointer("/script/exec") {
            Some(Value::Array(lines)) => lines
                .iter()
                .any(|line| line.as_str().is_some_and(|line| !line.trim().is_empty())),
            Some(Value::String(code)) => !code.trim().is_empty(),
            Some(_) | None => false,
        };
        if has_code {
            imported.skip("scripts");
        }
    }
}

fn walk_items(
    items: &[Value],
    path: &mut Vec<String>,
    inherited_auth: Option<&Value>,
    imported: &mut Imported,
) {
    for (index, item) in items.iter().enumerate() {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Sem nome")
            .to_owned();
        count_scripts(item, imported);
        if let Some(children) = item.get("item").and_then(Value::as_array) {
            path.push(name);
            walk_items(children, path, own_auth(item).or(inherited_auth), imported);
            path.pop();
        } else if let Some(request) = item.get("request") {
            if has_items(item.get("response")) {
                imported.skip("respostas de exemplo");
            }
            if has_items(request.pointer("/url/variable")) {
                imported.skip("variáveis de caminho");
            }
            let mut parsed = parse_request(&name, request, imported);
            if let Some(auth) = own_auth(request).or(inherited_auth) {
                parsed.auth = parse_auth(auth, imported);
            }
            parsed.seq = Some(index as i32 + 1);
            imported.requests.push((path.clone(), parsed));
        }
    }
}

fn parse_request(name: &str, request: &Value, imported: &mut Imported) -> ApiRequest {
    let mut parsed = ApiRequest {
        name: name.to_owned(),
        ..Default::default()
    };
    // A request may be just a URL string.
    if let Some(url) = request.as_str() {
        parsed.url = url.to_owned();
        return parsed;
    }
    if let Some(method) = request.get("method").and_then(Value::as_str) {
        parsed.method = HttpMethod::parse(method).unwrap_or_else(|| {
            imported.skip(format!("método {method}"));
            HttpMethod::default()
        });
    }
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
        parsed.body = parse_body(body, imported);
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

fn parse_body(body: &Value, imported: &mut Imported) -> RequestBody {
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
                ..Default::default()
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
                ..Default::default()
            }
        }
        Some("graphql") => {
            let text = |key: &str| value_text(body.pointer(&format!("/graphql/{key}")));
            RequestBody {
                kind: BodyKind::Graphql,
                content: text("query"),
                variables: text("variables"),
            }
        }
        Some(mode) => {
            imported.skip(format!("corpo {mode}"));
            RequestBody::default()
        }
        None => RequestBody::default(),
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

fn parse_auth(auth: &Value, imported: &mut Imported) -> RequestAuth {
    match auth.get("type").and_then(Value::as_str) {
        Some("bearer") => RequestAuth::Bearer {
            token: auth_field(auth, "bearer", "token"),
        },
        Some("basic") => RequestAuth::Basic {
            username: auth_field(auth, "basic", "username"),
            password: auth_field(auth, "basic", "password"),
        },
        Some("oauth2") => parse_oauth2(auth, imported),
        Some("noauth") | None => RequestAuth::None,
        Some(kind) => {
            imported.skip(format!("autenticação {kind}"));
            RequestAuth::None
        }
    }
}

fn parse_oauth2(auth: &Value, imported: &mut Imported) -> RequestAuth {
    let field = |key: &str| auth_field(auth, "oauth2", key);
    let grant = match field("grant_type").as_str() {
        "authorization_code" | "authorization_code_with_pkce" | "" => {
            OAuth2Grant::AuthorizationCode
        }
        "client_credentials" => OAuth2Grant::ClientCredentials,
        grant => {
            imported.skip(format!("autenticação oauth2 ({grant})"));
            return RequestAuth::None;
        }
    };
    if field("accessTokenUrl").is_empty() {
        imported.skip("autenticação oauth2".to_owned());
        return RequestAuth::None;
    }
    // Postman's own page is the usual one, and nothing here answers for it.
    let redirect_url = Some(field("redirect_uri"))
        .filter(|address| is_loopback_redirect(address))
        .unwrap_or_default();
    RequestAuth::OAuth2(OAuth2Config {
        grant,
        authorize_url: field("authUrl"),
        token_url: field("accessTokenUrl"),
        client_id: field("clientId"),
        client_secret: field("clientSecret"),
        scope: field("scope"),
        audience: field("audience"),
        redirect_url,
        client_auth: match field("client_authentication").as_str() {
            "body" => OAuth2ClientAuth::Body,
            _ => OAuth2ClientAuth::Header,
        },
    })
}

fn export_oauth2(config: &OAuth2Config) -> Value {
    let grant = match config.grant {
        OAuth2Grant::AuthorizationCode => "authorization_code_with_pkce",
        OAuth2Grant::ClientCredentials => "client_credentials",
    };
    let client_auth = match config.client_auth {
        OAuth2ClientAuth::Header => "header",
        OAuth2ClientAuth::Body => "body",
    };
    let fields: Vec<Value> = [
        ("grant_type", grant),
        ("authUrl", config.authorize_url.as_str()),
        ("accessTokenUrl", config.token_url.as_str()),
        ("clientId", config.client_id.as_str()),
        ("clientSecret", config.client_secret.as_str()),
        ("scope", config.scope.as_str()),
        ("audience", config.audience.as_str()),
        ("redirect_uri", config.redirect_url.as_str()),
        ("client_authentication", client_auth),
        ("challengeAlgorithm", "S256"),
        ("addTokenTo", "header"),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .map(|(key, value)| json!({ "key": key, "value": value, "type": "string" }))
    .collect();
    json!({ "type": "oauth2", "oauth2": fields })
}

/// Secrets being moved out of the files, each with the variable that stands for it.
struct Vault {
    taken: HashSet<String>,
    /// `(variable, value)`.
    secrets: Vec<(String, String)>,
}

impl Vault {
    /// `text` with a variable in the place of everything written literally.
    fn protect(&mut self, text: &str, hint: &str) -> String {
        segments(text)
            .into_iter()
            .map(|segment| match segment {
                Segment::Text(literal) if literal.trim().is_empty() => literal,
                Segment::Text(literal) => format!("{{{{{}}}}}", self.variable_for(literal, hint)),
                Segment::Variable(name) => format!("{{{{{name}}}}}"),
            })
            .collect()
    }

    fn variable_for(&mut self, value: String, hint: &str) -> String {
        if let Some((name, _)) = self.secrets.iter().find(|(_, known)| *known == value) {
            return name.clone();
        }
        let base = format!("{hint}-postman");
        let name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|candidate| !self.taken.contains(candidate))
            .unwrap_or(base);
        self.taken.insert(name.clone());
        self.secrets.push((name.clone(), value));
        name
    }
}

/// Takes passwords, tokens and secret variables out of `imported`, leaving references to secret
/// variables, and returns what has to be stored outside the files.
pub fn take_secrets(imported: &mut Imported, collection: &Collection) -> Vec<ImportedSecret> {
    let mut vault = Vault {
        taken: collection
            .environments
            .iter()
            .flat_map(|environment| &environment.variables)
            .chain(&imported.variables)
            .chain(imported.environments.iter().flat_map(|env| &env.variables))
            .map(|variable| variable.name.clone())
            .chain(
                imported
                    .requests
                    .iter()
                    .flat_map(|(_, request)| names_used(request)),
            )
            .collect(),
        secrets: Vec::new(),
    };
    for (_, request) in &mut imported.requests {
        match &mut request.auth {
            RequestAuth::None => {}
            RequestAuth::Bearer { token } => *token = vault.protect(token, "token"),
            RequestAuth::Basic { password, .. } => *password = vault.protect(password, "senha"),
            RequestAuth::OAuth2(config) => {
                config.client_secret = vault.protect(&config.client_secret, "clientSecret");
            }
        }
        for header in &mut request.headers {
            if !is_credential_header(&header.name) || header.name.eq_ignore_ascii_case("host") {
                continue;
            }
            let hint = slugify(&header.name);
            header.value = match header.value.split_once(' ') {
                Some((scheme, credential)) if hint == "authorization" => {
                    format!("{scheme} {}", vault.protect(credential, "token"))
                }
                Some(_) | None => vault.protect(&header.value, &hint),
            };
        }
    }
    let secret = |environment: &str, name: String, value: String| ImportedSecret {
        environment: environment.to_owned(),
        name,
        value,
    };
    let generated: Vec<Variable> = vault
        .secrets
        .iter()
        .map(|(name, _)| Variable {
            name: name.clone(),
            secret: true,
            ..Default::default()
        })
        .collect();
    let mut secrets: Vec<ImportedSecret> = vault
        .secrets
        .into_iter()
        .map(|(name, value)| secret(BASE_ENVIRONMENT_ID, name, value))
        .collect();
    let ids = environment_ids(collection, &imported.environments);
    let environments = ids.iter().map(String::as_str).zip(
        imported
            .environments
            .iter_mut()
            .map(|environment| &mut environment.variables),
    );
    for (id, variables) in
        std::iter::once((BASE_ENVIRONMENT_ID, &mut imported.variables)).chain(environments)
    {
        let known = collection.environment(id);
        for variable in variables.iter_mut().filter(|variable| variable.secret) {
            let value = std::mem::take(&mut variable.value);
            let is_new = known.is_none_or(|known| known.variable(&variable.name).is_none());
            if is_new && !value.is_empty() {
                secrets.push(secret(id, variable.name.clone(), value));
            }
        }
    }
    imported.variables.extend(generated);
    secrets
}

/// The environment of `collection` each imported one goes to: the one with its name, or a new one.
fn environment_ids(collection: &Collection, imported: &[ImportedEnvironment]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for environment in imported {
        let name = environment.name.trim().to_lowercase();
        let known = collection
            .environments
            .iter()
            .find(|known| known.name.to_lowercase() == name && !ids.contains(&known.id));
        let id = known.map_or_else(
            || {
                let base = file_stem(&environment.name);
                std::iter::once(base.clone())
                    .chain((2..).map(|n| format!("{base}-{n}")))
                    .find(|id| {
                        !is_reserved(id)
                            && collection.environment(id).is_none()
                            && !ids.contains(id)
                    })
                    .unwrap_or(base)
            },
            |known| known.id.clone(),
        );
        ids.push(id);
    }
    ids
}

fn names_used(request: &ApiRequest) -> Vec<String> {
    let fields = request.params.iter().chain(&request.headers);
    [&request.url, &request.body.content, &request.body.variables]
        .into_iter()
        .chain(request.auth.texts())
        .chain(fields.flat_map(|field| [&field.name, &field.value]))
        .flat_map(|text| referenced_names(text))
        .collect()
}

/// Adds the imported requests to `collection` without overwriting existing files, and the
/// imported variables to the environments that do not define them yet.
pub fn merge(collection: &Collection, imported: Imported) -> Collection {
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
            let slug = file_stem(name);
            if path.is_empty() && slug == ENVIRONMENTS_DIR {
                path.push_str(&format!("{slug}-2"));
            } else {
                path.push_str(&slug);
            }
            display = name.clone();
        }
        let base = file_stem(&request.name);
        let file = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|candidate| {
                !is_reserved(candidate)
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
    let ids = environment_ids(collection, &imported.environments);
    for (id, environment) in ids.iter().zip(&imported.environments) {
        if merged.environment(id).is_none() {
            let color = ENVIRONMENT_COLORS[merged.environments.len() % ENVIRONMENT_COLORS.len()];
            let mut new = Environment::new(id.clone(), environment.name.trim());
            new.color = Some(color.to_owned());
            merged.environments.push(new);
        }
    }
    let environments = imported.environments.into_iter().map(|env| env.variables);
    for (id, variables) in std::iter::once((BASE_ENVIRONMENT_ID, imported.variables))
        .chain(ids.iter().map(String::as_str).zip(environments))
    {
        let Some(known) = merged.environments.iter_mut().find(|env| env.id == id) else {
            continue;
        };
        for variable in variables {
            if known.variable(&variable.name).is_none() {
                known.variables.push(variable);
            }
        }
    }
    merged
}

pub fn export(collection: &Collection) -> String {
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
        BodyKind::Graphql => {
            body.insert("mode".to_owned(), json!("graphql"));
            body.insert(
                "graphql".to_owned(),
                json!({ "query": request.body.content, "variables": request.body.variables }),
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
        RequestAuth::OAuth2(config) => export_oauth2(config),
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
