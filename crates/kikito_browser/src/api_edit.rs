//! Tools that write the collections of the Kikito API tab.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use kikito_api::edit::{
    self, Batch, Change, Deletion, EnvironmentEdit, Existing, Report, RequestEdit, Target,
    VariableEdit,
};
use kikito_api::import::{self, Source};
use kikito_api::model::{
    BodyKind, ChainedSource, HttpMethod, KeyValue, OAuth2ClientAuth, OAuth2Config, OAuth2Grant,
    RequestAuth, RequestBody, Variable,
};
use kikito_api::postman::Imported;
use serde_json::{Map, Value, json};

use crate::api::{
    MAX_BODY_BYTES, collection_property, describe_error, failure, pretty, project_property,
    read_limited,
};
use crate::designs::project_folder;
use crate::tools::{self, ToolResult, string_arg};

const MAX_REQUESTS: usize = 1_000;
const MAX_REPORTED: usize = 300;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);

/// The parsers also take the shorter forms agents tend to send, such as `{"pagina": 1}`; the
/// schemas show a single one, because not every client understands alternatives.
fn fields_schema(description: &str) -> Value {
    json!({
        "type": "array",
        "description": description,
        "items": {
            "type": "object",
            "properties": {
                "name": { "type": "string", "description": "Nome do campo." },
                "value": { "type": "string", "description": "Valor; aceita {{variavel}}." },
                "enabled": { "type": "boolean", "description": "false deixa o campo salvo, mas não o envia." },
            },
            "required": ["name"],
            "additionalProperties": false,
        },
    })
}

fn requests_schema() -> Value {
    json!({
        "type": "array",
        "maxItems": MAX_REQUESTS,
        "description": "Requisições a criar ou alterar. Ao alterar, o que você não enviar fica como está.",
        "items": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "folder": { "type": "string", "description": "Nome da pasta, criada se faltar; use / para subpastas (\"Clientes/Endereços\"). Normalmente o controller ou módulo." },
                "name": { "type": "string", "description": "Nome mostrado na aba, por exemplo \"Criar cliente\"." },
                "method": { "type": "string", "enum": ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "WS"], "description": "Padrão: GET. WS abre um WebSocket, e o body é a mensagem a enviar." },
                "url": { "type": "string", "description": "Rota como está no código (\"/clientes/{id}\", \"/clientes/:id\") ou URL com variáveis (\"{{baseUrl}}/clientes/{{id}}\")." },
                "params": fields_schema("Query string: [{\"name\": \"pagina\", \"value\": \"1\"}]."),
                "headers": fields_schema("Cabeçalhos: [{\"name\": \"X-Tenant\", \"value\": \"{{tenant}}\"}]. Content-Type e Authorization saem sozinhos de body e auth."),
                "auth": {
                    "description": "{\"type\":\"bearer\",\"token\":\"{{token}}\"}, {\"type\":\"basic\",\"username\":\"…\",\"password\":\"{{password}}\"}, {\"type\":\"oauth2\",\"grant\":\"client_credentials\",\"token_url\":\"…\",\"client_id\":\"…\",\"client_secret\":\"{{clientSecret}}\"} ou {\"type\":\"none\"}.",
                    "type": "object",
                    "properties": {
                        "type": { "type": "string", "enum": ["none", "bearer", "basic", "oauth2"], "description": "Tipo de autenticação." },
                        "token": { "type": "string", "description": "Só em bearer. Padrão: {{token}}." },
                        "username": { "type": "string", "description": "Só em basic. Padrão: {{username}}." },
                        "password": { "type": "string", "description": "Só em basic. Padrão: {{password}}." },
                        "grant": { "type": "string", "enum": ["authorization_code", "client_credentials"], "description": "Só em oauth2. authorization_code (padrão, com PKCE) pede que o usuário entre pelo navegador na aba Auth; client_credentials não pede nada." },
                        "authorize_url": { "type": "string", "description": "Só em oauth2 com authorization_code: página de login." },
                        "token_url": { "type": "string", "description": "Só em oauth2, obrigatório: endereço que dá o token." },
                        "client_id": { "type": "string", "description": "Só em oauth2, obrigatório." },
                        "client_secret": { "type": "string", "description": "Só em oauth2; não envie para cliente público. Use {{variavel}} secreta." },
                        "scope": { "type": "string", "description": "Só em oauth2: escopos separados por espaço." },
                        "audience": { "type": "string", "description": "Só em oauth2, se o servidor pedir." },
                        "redirect_url": { "type": "string", "description": "Só em oauth2: retorno em http://127.0.0.1 ou http://localhost. Vazio usa uma porta livre." },
                        "client_auth": { "type": "string", "enum": ["header", "body"], "description": "Só em oauth2: como o client secret vai. Padrão: header." },
                    },
                    "required": ["type"],
                    "additionalProperties": false,
                },
                "body": {
                    "type": "object",
                    "description": "O próprio JSON do corpo ({\"nome\": \"Ana\"}), ou {\"type\": \"json\"|\"text\"|\"form\"|\"graphql\"|\"none\", \"content\": …} para escolher o tipo. Em graphql, content é a consulta, e variables, ao lado, um objeto. Em form, content é {\"campo\": \"valor\"}. Corpo que é uma lista: {\"type\": \"json\", \"content\": \"[…]\"}.",
                },
                "tests": {
                    "type": "string",
                    "description": "Asserções, uma por linha: \"status == 200\\njson $.id exists\". Lista completa em kikito_guia, tópico api.",
                },
                "key": { "type": "string", "description": "Para alterar uma requisição certa: a key de api_list (pasta/arquivo). Sem ela, a rota decide." },
                "separate": { "type": "boolean", "description": "true cria mais um exemplo de uma rota que já está na coleção, com outro nome." },
            },
        },
    })
}

fn environments_schema() -> Value {
    json!({
        "type": "array",
        "description": "Ambientes e suas variáveis. \"Base\" vale para todos; os outros (\"Local\", \"Produção\") só mudam o que difere.",
        "items": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "name": { "type": "string", "description": "Nome do ambiente, criado se faltar." },
                "color": { "type": "string", "description": "Cor na aba, em #RRGGBB. Opcional." },
                "variables": {
                    "type": "array",
                    "description": "Variáveis a criar ou alterar; as outras ficam como estão.",
                    "items": {
                        "type": "object",
                        "additionalProperties": false,
                        "properties": {
                            "name": { "type": "string", "description": "Nome, sem espaços nem chaves." },
                            "value": { "type": "string", "description": "Valor fixo, como \"http://localhost:5000\"." },
                            "secret": { "type": "boolean", "description": "true guarda o valor só neste computador (.local, fora do git)." },
                            "from": {
                                "type": "object",
                                "description": "Em vez de value: tira o valor da resposta de outra requisição.",
                                "properties": {
                                    "request": { "type": "string", "description": "Requisição de origem, como \"POST /auth/login\"." },
                                    "path": { "type": "string", "description": "Caminho no JSON da resposta, como \"$.token\"." },
                                },
                                "required": ["request", "path"],
                                "additionalProperties": false,
                            },
                        },
                        "required": ["name"],
                    },
                },
            },
            "required": ["name"],
        },
    })
}

pub(crate) fn save_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "project": project_property(),
            "collection": {
                "type": "string",
                "description": "Coleção onde gravar; é criada se não existir. Padrão: a única do projeto ou uma nova, \"<projeto> API\".",
            },
            "requests": requests_schema(),
            "environments": environments_schema(),
            "dry_run": { "type": "boolean", "description": "true só mostra o que mudaria, sem gravar." },
        },
    })
}

pub(crate) fn import_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "project": project_property(),
            "path": { "type": "string", "description": "Arquivo OpenAPI/Swagger (JSON ou YAML), coleção do Postman v2.1 ou exportação do Insomnia (v4 JSON ou v5 YAML). Relativo ao projeto ou absoluto." },
            "url": { "type": "string", "description": "Em vez de path: endereço do documento, como http://localhost:5000/swagger/v1/swagger.json." },
            "collection": { "type": "string", "description": "Coleção onde gravar; é criada se não existir. Padrão: a única do projeto ou uma nova com o nome do documento." },
            "folder": { "type": "string", "description": "Pasta onde pôr tudo." },
            "base_url": { "type": "string", "description": "Valor de baseUrl em Base, no lugar do que o documento diz." },
            "dry_run": { "type": "boolean", "description": "true só mostra o que mudaria, sem gravar." },
        },
    })
}

pub(crate) fn move_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "project": project_property(),
            "collection": collection_property(),
            "request": { "type": "string", "description": "Requisição: key, \"GET /rota\" ou nome." },
            "folder": { "type": "string", "description": "Em vez de request: pasta a mover ou renomear. Sem request nem folder, vale para a coleção." },
            "to_folder": { "type": "string", "description": "Pasta de destino, criada se faltar; \"\" é a raiz." },
            "new_name": { "type": "string", "description": "Novo nome mostrado na aba." },
        },
    })
}

pub(crate) fn delete_schema() -> Value {
    let names = |description: &str| {
        json!({
            "type": "array",
            "items": { "type": "string" },
            "description": description,
        })
    };
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "project": project_property(),
            "collection": collection_property(),
            "requests": names("Keys, rotas (\"GET /x\") ou nomes."),
            "folders": names("Pastas, com tudo o que têm dentro."),
            "environments": names("Ambientes; Base não pode ser excluído."),
            "variables": {
                "type": "array",
                "description": "Variáveis a tirar de um ambiente.",
                "items": {
                    "type": "object",
                    "properties": {
                        "environment": { "type": "string", "description": "Nome do ambiente." },
                        "name": { "type": "string", "description": "Nome da variável." },
                    },
                    "required": ["environment", "name"],
                    "additionalProperties": false,
                },
            },
            "whole_collection": { "type": "boolean", "description": "true exclui a coleção inteira." },
            "confirm": { "type": "boolean", "description": "Sem true, nada é excluído: a resposta lista o que seria. Confirme com o usuário antes." },
        },
    })
}

fn array(arguments: &Value, name: &str) -> Result<Vec<Value>, String> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(_) => Err(format!("{name} precisa ser uma lista")),
    }
}

fn object<'a>(value: &'a Value, allowed: &[&str]) -> Result<&'a Map<String, Value>, String> {
    let map = value.as_object().ok_or("precisa ser um objeto")?;
    match map.keys().find(|key| !allowed.contains(&key.as_str())) {
        Some(key) => {
            let hint = match key.as_str() {
                "path" | "route" | "endpoint" if allowed.contains(&"url") => " (use url)",
                "query" if allowed.contains(&"params") => " (use params)",
                "description" | "title" if allowed.contains(&"name") => " (use name)",
                "assertions" if allowed.contains(&"tests") => " (use tests)",
                _ => "",
            };
            Err(format!(
                "campo desconhecido «{key}»{hint}; aceitos: {}",
                allowed.join(", ")
            ))
        }
        None => Ok(map),
    }
}

fn optional_text(map: &Map<String, Value>, name: &str) -> Result<Option<String>, String> {
    match map.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => scalar(value)
            .map(Some)
            .ok_or(format!("{name} precisa ser texto")),
    }
}

fn flag(map: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    match map.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("{name} precisa ser true ou false")),
    }
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

fn key_values(value: Option<&Value>, name: &str) -> Result<Option<Vec<KeyValue>>, String> {
    let of = |field: &str| format!("{name}.{field} precisa ser texto, número ou booleano");
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(fields)) => fields
            .iter()
            .map(|(field, value)| {
                Ok(KeyValue {
                    name: field.clone(),
                    value: scalar(value).ok_or_else(|| of(field))?,
                    enabled: true,
                })
            })
            .collect::<Result<_, _>>()
            .map(Some),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                let map = object(item, &["name", "value", "enabled"])
                    .map_err(|error| format!("{name}: {error}"))?;
                Ok(KeyValue {
                    name: optional_text(map, "name")?.ok_or(format!("{name}: falta name"))?,
                    value: optional_text(map, "value")?.unwrap_or_default(),
                    enabled: flag(map, "enabled")?.unwrap_or(true),
                })
            })
            .collect::<Result<_, String>>()
            .map(Some),
        Some(_) => Err(format!("{name} precisa ser um objeto ou uma lista")),
    }
}

fn auth(value: Option<&Value>) -> Result<Option<RequestAuth>, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let kind = value.get("type").and_then(Value::as_str);
    let allowed: &[&str] = match kind {
        Some("oauth2") => &[
            "type",
            "grant",
            "authorize_url",
            "token_url",
            "client_id",
            "client_secret",
            "scope",
            "audience",
            "redirect_url",
            "client_auth",
        ],
        Some(_) | None => &["type", "token", "username", "password"],
    };
    let map = object(value, allowed).map_err(|error| format!("auth: {error}"))?;
    let field = |name: &str, default: &str| {
        optional_text(map, name).map(|text| text.unwrap_or_else(|| default.to_owned()))
    };
    match kind {
        Some("none") => Ok(Some(RequestAuth::None)),
        Some("bearer") => Ok(Some(RequestAuth::Bearer {
            token: field("token", "{{token}}")?,
        })),
        Some("basic") => Ok(Some(RequestAuth::Basic {
            username: field("username", "{{username}}")?,
            password: field("password", "{{password}}")?,
        })),
        Some("oauth2") => oauth2(map).map(|config| Some(RequestAuth::OAuth2(config))),
        Some(_) | None => Err(
            "auth.type precisa ser none, bearer, basic ou oauth2; para chave de API use headers \
             ou params"
                .to_owned(),
        ),
    }
}

fn oauth2(map: &Map<String, Value>) -> Result<OAuth2Config, String> {
    let text = |name: &str| optional_text(map, name).map(Option::unwrap_or_default);
    let config = OAuth2Config {
        grant: match text("grant")?.as_str() {
            "" | "authorization_code" => OAuth2Grant::AuthorizationCode,
            "client_credentials" => OAuth2Grant::ClientCredentials,
            other => {
                return Err(format!(
                    "auth.grant «{other}» não existe na aba API; use authorization_code ou \
                     client_credentials"
                ));
            }
        },
        authorize_url: text("authorize_url")?,
        token_url: text("token_url")?,
        client_id: text("client_id")?,
        client_secret: text("client_secret")?,
        scope: text("scope")?,
        audience: text("audience")?,
        redirect_url: text("redirect_url")?,
        client_auth: match text("client_auth")?.as_str() {
            "" | "header" => OAuth2ClientAuth::Header,
            "body" => OAuth2ClientAuth::Body,
            _ => return Err("auth.client_auth precisa ser header ou body".to_owned()),
        },
    };
    if config.token_url.is_empty() || config.client_id.is_empty() {
        return Err("auth oauth2 precisa de token_url e client_id".to_owned());
    }
    if config.grant == OAuth2Grant::AuthorizationCode && config.authorize_url.is_empty() {
        return Err("auth oauth2 com authorization_code precisa de authorize_url".to_owned());
    }
    Ok(config)
}

fn body(value: Option<&Value>) -> Result<Option<RequestBody>, String> {
    let json = |value: &Value| RequestBody {
        kind: BodyKind::Json,
        content: serde_json::to_string_pretty(value).unwrap_or_default(),
        ..Default::default()
    };
    let value = match value {
        None => return Ok(None),
        Some(Value::Null) => return Ok(Some(RequestBody::default())),
        Some(value) => value,
    };
    if let Some(map) = value.as_object()
        && map
            .keys()
            .all(|key| matches!(key.as_str(), "type" | "content" | "variables"))
        && let Some(kind) = map.get("type").and_then(Value::as_str)
        && let Some(kind) = match kind {
            "none" => Some(BodyKind::None),
            "json" => Some(BodyKind::Json),
            "text" => Some(BodyKind::Text),
            "form" => Some(BodyKind::Form),
            "graphql" => Some(BodyKind::Graphql),
            _ => None,
        }
        && (kind == BodyKind::Graphql || !map.contains_key("variables"))
    {
        let content = map.get("content").unwrap_or(&Value::Null);
        let content = match (kind, content) {
            (BodyKind::None, _) | (_, Value::Null) => String::new(),
            (_, Value::String(text)) => text.clone(),
            (BodyKind::Form, _) => {
                let fields = key_values(Some(content), "body.content")?.unwrap_or_default();
                kikito_api::http::format_key_values(&fields, "=")
            }
            (BodyKind::Graphql, _) => {
                return Err("em graphql, body.content é o texto da consulta".to_owned());
            }
            (BodyKind::Json | BodyKind::Text, content) => json(content).content,
        };
        let variables = match map.get("variables") {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(text)) => text.clone(),
            Some(variables) => json(variables).content,
        };
        return Ok(Some(RequestBody {
            kind,
            content,
            variables,
        }));
    }
    Ok(Some(match value {
        Value::String(text) => RequestBody {
            kind: if text.trim_start().starts_with(['{', '[']) {
                BodyKind::Json
            } else {
                BodyKind::Text
            },
            content: text.clone(),
            ..Default::default()
        },
        value => json(value),
    }))
}

fn parse_request(value: &Value) -> Result<RequestEdit, String> {
    let map = object(
        value,
        &[
            "folder", "name", "method", "url", "params", "headers", "auth", "body", "tests", "key",
            "separate",
        ],
    )?;
    let method = optional_text(map, "method")?
        .map(|method| {
            HttpMethod::parse(&method).ok_or(format!(
                "método «{method}» não existe na aba API; use GET, POST, PUT, PATCH, DELETE, HEAD, \
                 OPTIONS ou WS"
            ))
        })
        .transpose()?;
    let tests = match map.get("tests") {
        Some(Value::Array(lines)) => Some(
            lines
                .iter()
                .map(|line| {
                    line.as_str()
                        .ok_or("tests precisa ser texto ou lista de textos")
                })
                .collect::<Result<Vec<_>, _>>()?
                .join("\n"),
        ),
        _ => optional_text(map, "tests")?,
    };
    let key = optional_text(map, "key")?.filter(|key| !key.is_empty());
    let body = body(map.get("body"))?;
    let is_graphql = body
        .as_ref()
        .is_some_and(|body| body.kind == BodyKind::Graphql);
    // GraphQL goes by POST; a request found by its key already has a method.
    let method = method.or((is_graphql && key.is_none()).then_some(HttpMethod::Post));
    Ok(RequestEdit {
        key,
        folder: optional_text(map, "folder")?,
        name: optional_text(map, "name")?,
        method,
        url: optional_text(map, "url")?,
        params: key_values(map.get("params"), "params")?,
        headers: key_values(map.get("headers"), "headers")?,
        auth: auth(map.get("auth"))?,
        body,
        tests,
        separate: flag(map, "separate")?.unwrap_or_default(),
    })
}

fn parse_environment(value: &Value) -> Result<EnvironmentEdit, String> {
    let map = object(value, &["name", "color", "variables"])?;
    let variables = match map.get("variables") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Object(fields)) => fields
            .iter()
            .map(|(name, value)| {
                Ok(VariableEdit {
                    name: name.clone(),
                    value: Some(scalar(value).ok_or(format!(
                        "o valor de «{name}» precisa ser texto; para secret ou from use a lista \
                         [{{\"name\": …}}]"
                    ))?),
                    ..Default::default()
                })
            })
            .collect::<Result<_, String>>()?,
        Some(Value::Array(items)) => items.iter().map(parse_variable).collect::<Result<_, _>>()?,
        Some(_) => return Err("variables precisa ser um objeto ou uma lista".to_owned()),
    };
    Ok(EnvironmentEdit {
        name: optional_text(map, "name")?.ok_or("falta name")?,
        color: optional_text(map, "color")?,
        variables,
    })
}

fn parse_variable(value: &Value) -> Result<VariableEdit, String> {
    let map = object(value, &["name", "value", "secret", "from"])?;
    let from = map
        .get("from")
        .filter(|from| !from.is_null())
        .map(|from| {
            let from = object(from, &["request", "path"]).map_err(|e| format!("from: {e}"))?;
            let part = |name: &str| {
                optional_text(from, name)?.ok_or(format!(
                    "from precisa de request (\"POST /auth/login\") e path (\"$.token\"); falta \
                     {name}"
                ))
            };
            Ok::<_, String>(ChainedSource {
                request: part("request")?,
                path: part("path")?,
            })
        })
        .transpose()?;
    Ok(VariableEdit {
        name: optional_text(map, "name")?.ok_or("variável sem name")?,
        value: optional_text(map, "value")?,
        secret: flag(map, "secret")?.unwrap_or_default(),
        from,
    })
}

fn parse_all<T>(
    arguments: &Value,
    name: &str,
    parse: impl Fn(&Value) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    array(arguments, name)?
        .iter()
        .enumerate()
        .map(|(index, item)| parse(item).map_err(|error| format!("{name}[{index}]: {error}")))
        .collect()
}

/// Badge of the requests this agent creates.
fn agent_name() -> String {
    let runs_in = |variable: &str| std::env::var_os(variable).is_some();
    if runs_in("CLAUDECODE") {
        "Claude"
    } else if runs_in("CODEX_SANDBOX") || runs_in("CODEX_THREAD_ID") {
        "Codex"
    } else {
        "Agente"
    }
    .to_owned()
}

pub(crate) fn save(arguments: &Value) -> ToolResult {
    object(
        arguments,
        &[
            "project",
            "collection",
            "requests",
            "environments",
            "dry_run",
        ],
    )?;
    let project = project_folder(arguments)?;
    let batch = Batch {
        requests: parse_all(arguments, "requests", parse_request)?,
        environments: parse_all(arguments, "environments", parse_environment)?,
        existing: Existing::Update,
        created_by: Some(agent_name()),
    };
    let collection = string_arg(arguments, "collection");
    if batch.requests.is_empty() && batch.environments.is_empty() && collection.is_none() {
        return Err(
            "nada para gravar: informe requests, environments ou collection. Exemplo: \
             {\"requests\": [{\"folder\": \"Clientes\", \"name\": \"Listar\", \"method\": \"GET\", \
             \"url\": \"/clientes\"}]}"
                .to_owned(),
        );
    }
    write(
        &project,
        collection,
        &batch,
        tools::flag(arguments, "dry_run"),
        Vec::new(),
    )
}

fn write(
    project: &Path,
    collection: Option<&str>,
    batch: &Batch,
    dry_run: bool,
    notes: Vec<String>,
) -> ToolResult {
    if batch.requests.len() > MAX_REQUESTS {
        return Err(format!(
            "{} requisições de uma vez; o limite é {MAX_REQUESTS}. Envie em partes",
            batch.requests.len()
        ));
    }
    let report = edit::save(project, collection, batch, dry_run).map_err(failure)?;
    pretty(&describe(&report, dry_run, notes))
}

fn describe(report: &Report, dry_run: bool, mut notes: Vec<String>) -> Value {
    let label = |change: Change| match change {
        Change::Created => "criada",
        Change::Updated => "alterada",
        Change::Unchanged => "igual",
    };
    let count = |change: Change| {
        report
            .requests
            .iter()
            .filter(|saved| saved.change == change)
            .count()
    };
    let changed: Vec<Value> = report
        .requests
        .iter()
        .filter(|saved| saved.change != Change::Unchanged)
        .take(MAX_REPORTED)
        .map(|saved| {
            json!({
                "key": saved.reference.key(),
                "route": format!("{} {}", saved.method.as_str(), saved.url),
                "change": label(saved.change),
            })
        })
        .collect();
    notes.extend(report.notes.iter().cloned());
    json!({
        "saved": !dry_run,
        "collection": { "name": report.collection.name, "slug": report.collection.slug, "new": report.is_new_collection },
        "created": count(Change::Created),
        "updated": count(Change::Updated),
        "unchanged": count(Change::Unchanged),
        "changes": changed,
        "environments": report.environments.iter()
            .map(|(name, change)| json!({ "name": name, "change": label(*change) }))
            .collect::<Vec<_>>(),
        "undefined_variables": report.undefined,
        "secrets_stored_locally": report.stored_secrets,
        "secrets_without_local_value": report.empty_secrets,
        "notes": notes,
    })
}

fn download(url: &str) -> Result<String, String> {
    let parsed = reqwest::Url::parse(url).map_err(|error| format!("url inválida: {error}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("url precisa começar com http:// ou https://; para um arquivo use path".into());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .build()
        .map_err(|error| error.to_string())?;
    let response = client
        .get(parsed)
        .send()
        .map_err(|error| format!("não foi possível baixar: {}", describe_error(&error)))?;
    if !response.status().is_success() {
        return Err(format!(
            "o endereço respondeu {}; confira se ele devolve o documento em JSON ou YAML",
            response.status()
        ));
    }
    read_document(response)
}

fn read_document(source: impl Read) -> Result<String, String> {
    let (bytes, truncated) = read_limited(source, MAX_BODY_BYTES)
        .map_err(|error| format!("falha ao ler o documento: {error}"))?;
    if truncated {
        return Err("o documento passa de 10 MiB".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "o documento não está em UTF-8".to_owned())
}

pub(crate) fn import(arguments: &Value) -> ToolResult {
    object(
        arguments,
        &[
            "project",
            "path",
            "url",
            "collection",
            "folder",
            "base_url",
            "dry_run",
        ],
    )?;
    let project = project_folder(arguments)?;
    let source_url = string_arg(arguments, "url");
    let text = match (string_arg(arguments, "path"), source_url) {
        (Some(path), None) => {
            let path = project.join(path);
            let file = fs::File::open(&path)
                .map_err(|error| format!("não foi possível abrir {}: {error}", path.display()))?;
            read_document(file)?
        }
        (None, Some(url)) => download(url)?,
        (Some(_), Some(_)) => return Err("informe path ou url, não os dois".to_owned()),
        (None, None) => return Err("informe path (arquivo) ou url do documento".to_owned()),
    };
    let import::Document {
        source,
        imported,
        servers,
    } = import::read(&text).map_err(failure)?;
    // An API serves its own description; an export may be hosted anywhere.
    let served_from = match source {
        Source::OpenApi => source_url,
        Source::Postman | Source::Insomnia => None,
    };
    let mut notes: Vec<String> = imported
        .skipped_summary()
        .map(|skipped| format!("Ficou de fora, por não existir na aba API: {skipped}"))
        .into_iter()
        .collect();
    let wanted = string_arg(arguments, "collection");
    let known = edit::open(&project, wanted).ok();
    let has_any = !kikito_api::storage::list_collections(&project)
        .map_err(failure)?
        .is_empty();
    let name = imported.name.clone();
    let collection = wanted.or((!has_any).then_some(name.as_str()));

    let is_known = |environment: &str, variable: &str| {
        known.as_ref().is_some_and(|collection| {
            edit::find_environment(collection, environment)
                .is_ok_and(|environment| environment.variable(variable).is_some())
        })
    };
    let environments = import_environments(
        &imported,
        &servers,
        served_from,
        string_arg(arguments, "base_url"),
        is_known,
        &mut notes,
    );
    let prefix = string_arg(arguments, "folder");
    let batch = Batch {
        requests: imported
            .requests
            .into_iter()
            .map(|(folders, request)| RequestEdit {
                folder: Some(
                    prefix
                        .into_iter()
                        .map(str::to_owned)
                        .chain(folders.into_iter().map(|name| name.replace('/', "-")))
                        .collect::<Vec<_>>()
                        .join("/"),
                ),
                name: Some(request.name.replace(['\n', '\r'], " ")),
                method: Some(request.method),
                url: Some(request.url),
                params: Some(request.params),
                headers: Some(request.headers),
                auth: Some(request.auth),
                body: Some(request.body),
                ..Default::default()
            })
            .collect(),
        environments,
        existing: Existing::Fill,
        created_by: Some(agent_name()),
    };
    write(
        &project,
        collection,
        &batch,
        tools::flag(arguments, "dry_run"),
        notes,
    )
}

/// What the document says about addresses and variables, leaving alone what is already defined.
fn import_environments(
    imported: &Imported,
    servers: &[(String, String)],
    source_url: Option<&str>,
    base_url: Option<&str>,
    is_known: impl Fn(&str, &str) -> bool,
    notes: &mut Vec<String>,
) -> Vec<EnvironmentEdit> {
    let source = source_url.and_then(|url| reqwest::Url::parse(url).ok());
    let mut addresses: Vec<(String, String)> = Vec::new();
    for (name, address) in servers {
        let absolute = reqwest::Url::parse(address)
            .ok()
            .or_else(|| source.as_ref().and_then(|source| source.join(address).ok()));
        match absolute {
            Some(url) => addresses.push((
                if name.is_empty() {
                    url.host_str().unwrap_or("Servidor").to_owned()
                } else {
                    name.clone()
                },
                url.as_str().trim_end_matches('/').to_owned(),
            )),
            None => notes.push(format!(
                "servidor «{address}» sem endereço completo; informe base_url"
            )),
        }
    }
    if addresses.is_empty()
        && let Some(source) = &source
    {
        let origin = source.origin().ascii_serialization();
        addresses.push(("Servidor".to_owned(), origin));
    }
    let address = |value: &str| VariableEdit {
        name: "baseUrl".to_owned(),
        value: Some(value.to_owned()),
        ..Default::default()
    };
    let mut base = EnvironmentEdit {
        name: "Base".to_owned(),
        ..Default::default()
    };
    match (base_url, addresses.first()) {
        (Some(url), _) => base.variables.push(address(url.trim_end_matches('/'))),
        (None, Some((_, url))) if !is_known("Base", "baseUrl") => base.variables.push(address(url)),
        (None, _) => {}
    }
    let missing = |environment: &str, variables: &[Variable]| -> Vec<VariableEdit> {
        variables
            .iter()
            .filter(|variable| !is_known(environment, &variable.name))
            .map(|variable| VariableEdit {
                name: variable.name.clone(),
                value: Some(variable.value.clone()),
                secret: variable.secret,
                from: None,
            })
            .collect()
    };
    let has_address = !base.variables.is_empty();
    base.variables.extend(
        missing("Base", &imported.variables)
            .into_iter()
            .filter(|variable| !has_address || variable.name != "baseUrl"),
    );
    let mut environments = vec![base];
    environments.extend(
        imported
            .environments
            .iter()
            .map(|environment| EnvironmentEdit {
                name: environment.name.clone(),
                color: None,
                variables: missing(&environment.name, &environment.variables),
            }),
    );
    if addresses.len() > 1 {
        environments.extend(
            addresses
                .iter()
                .filter(|(name, _)| !is_known(name, "baseUrl"))
                .map(|(name, url)| EnvironmentEdit {
                    name: name.clone(),
                    color: None,
                    variables: vec![address(url)],
                }),
        );
    }
    environments
}

pub(crate) fn relocate(arguments: &Value) -> ToolResult {
    let map = object(
        arguments,
        &[
            "project",
            "collection",
            "request",
            "folder",
            "to_folder",
            "new_name",
        ],
    )?;
    let project = project_folder(arguments)?;
    let target = match (
        string_arg(arguments, "request"),
        string_arg(arguments, "folder"),
    ) {
        (Some(request), None) => Target::Request(request.to_owned()),
        (None, Some(folder)) => Target::Folder(folder.to_owned()),
        (None, None) => Target::Collection,
        (Some(_), Some(_)) => {
            return Err(
                "informe request ou folder, não os dois; o destino vai em to_folder".to_owned(),
            );
        }
    };
    let to_folder = optional_text(map, "to_folder")?;
    edit::relocate(
        &project,
        string_arg(arguments, "collection"),
        &target,
        to_folder.as_deref(),
        string_arg(arguments, "new_name"),
    )
    .map_err(failure)
}

pub(crate) fn delete(arguments: &Value) -> ToolResult {
    object(
        arguments,
        &[
            "project",
            "collection",
            "requests",
            "folders",
            "environments",
            "variables",
            "whole_collection",
            "confirm",
        ],
    )?;
    let project = project_folder(arguments)?;
    let name = |value: &Value| {
        value
            .as_str()
            .map(str::to_owned)
            .ok_or("precisa ser texto".into())
    };
    let deletion = Deletion {
        whole_collection: tools::flag(arguments, "whole_collection"),
        requests: parse_all(arguments, "requests", name)?,
        folders: parse_all(arguments, "folders", name)?,
        environments: parse_all(arguments, "environments", name)?,
        variables: parse_all(arguments, "variables", |value| {
            let map = object(value, &["environment", "name"])?;
            Ok((
                optional_text(map, "environment")?.ok_or("falta environment")?,
                optional_text(map, "name")?.ok_or("falta name")?,
            ))
        })?,
    };
    let confirmed = tools::flag(arguments, "confirm");
    let (items, trash) = edit::delete(
        &project,
        string_arg(arguments, "collection"),
        &deletion,
        confirmed,
    )
    .map_err(failure)?;
    let list = items
        .iter()
        .map(|item| format!("- {item}"))
        .collect::<Vec<_>>()
        .join("\n");
    if !confirmed {
        return Err(format!(
            "Nada foi excluído. Seriam excluídos:\n{list}\nConfirme com o usuário e repita a \
             chamada com confirm: true."
        ));
    }
    let kept = trash
        .map(|trash| {
            format!("\nOs arquivos ficaram em {trash} (fora do git), caso precise voltar.")
        })
        .unwrap_or_default();
    Ok(format!("Excluídos:\n{list}{kept}"))
}

#[cfg(test)]
#[path = "api_edit_tests.rs"]
mod tests;
