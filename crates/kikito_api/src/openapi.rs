//! OpenAPI 3 and Swagger 2 import, in JSON or YAML.

use std::collections::BTreeMap;

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value, json};

use crate::model::{
    ApiRequest, BodyKind, HttpMethod, KeyValue, RequestAuth, RequestBody, Variable,
};
use crate::postman::Imported;
use crate::routes::to_url;

const METHODS: [&str; 7] = ["get", "post", "put", "patch", "delete", "head", "options"];
/// Examples stop here: schemas refer to one another, often in circles.
const MAX_EXAMPLE_DEPTH: usize = 6;
const MAX_EXAMPLE_VALUES: usize = 400;

pub struct Document {
    pub imported: Imported,
    /// `(description, address)`, in the order of the document.
    pub servers: Vec<(String, String)>,
}

/// Whether `document` is a description this module reads.
pub fn is_openapi(document: &Value) -> bool {
    document.get("openapi").is_some() || document.get("swagger").is_some()
}

/// Reads JSON or YAML.
pub fn parse(text: &str) -> Result<Value> {
    let text = text.trim_start_matches('\u{feff}');
    match serde_json::from_str(text) {
        Ok(document) => Ok(document),
        Err(error) if text.trim_start().starts_with('{') => Err(anyhow!("JSON inválido: {error}")),
        Err(_) => serde_yaml::from_str(text).map_err(|error| anyhow!("YAML inválido: {error}")),
    }
}

pub fn import(document: &Value) -> Result<Document> {
    if !is_openapi(document) {
        bail!("não parece um documento OpenAPI (falta \"openapi\" ou \"swagger\")");
    }
    let paths = document
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("o documento OpenAPI não tem \"paths\""))?;
    let name = document
        .pointer("/info/title")
        .and_then(Value::as_str)
        .unwrap_or("API importada")
        .to_owned();
    let mut reader = Reader {
        document,
        imported: Imported {
            name,
            ..Default::default()
        },
    };
    for (path, item) in paths {
        let item = reader.resolve(item);
        let shared = list(item.get("parameters"));
        for method in METHODS {
            if let Some(operation) = item.get(method) {
                reader.operation(path, method, operation, &shared);
            }
        }
        if item.get("trace").is_some() {
            reader.skip("método TRACE");
        }
    }
    Ok(Document {
        servers: servers(document),
        imported: reader.imported,
    })
}

fn list(value: Option<&Value>) -> Vec<Value> {
    value.and_then(Value::as_array).cloned().unwrap_or_default()
}

fn servers(document: &Value) -> Vec<(String, String)> {
    if document.get("swagger").is_some() {
        let base = document
            .get("basePath")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let host = document.get("host").and_then(Value::as_str);
        let scheme = document
            .pointer("/schemes/0")
            .and_then(Value::as_str)
            .unwrap_or("https");
        return match host {
            Some(host) => vec![(String::new(), format!("{scheme}://{host}{base}"))],
            None if base.trim_matches('/').is_empty() => Vec::new(),
            None => vec![(String::new(), base.to_owned())],
        }
        .into_iter()
        .map(|(name, url)| (name, url.trim_end_matches('/').to_owned()))
        .collect();
    }
    list(document.get("servers"))
        .iter()
        .filter_map(|server| {
            let mut url = server.get("url")?.as_str()?.to_owned();
            for (name, variable) in server
                .get("variables")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                if let Some(default) = variable.get("default") {
                    url = url.replace(&format!("{{{name}}}"), &text(default));
                }
            }
            let description = server
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let url = url.trim_end_matches('/').to_owned();
            (!url.is_empty()).then(|| (description.trim().to_owned(), url))
        })
        .collect()
}

fn text(value: &Value) -> String {
    crate::variables::value_to_text(value)
}

struct Reader<'a> {
    document: &'a Value,
    imported: Imported,
}

impl Reader<'_> {
    fn skip(&mut self, what: impl Into<String>) {
        *self.imported.skipped.entry(what.into()).or_default() += 1;
    }

    /// Follows `$ref`s inside the document.
    fn resolve(&self, value: &Value) -> Value {
        let mut value = value;
        for _ in 0..16 {
            let target = value
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|reference| reference.strip_prefix('#'))
                .and_then(|pointer| self.document.pointer(pointer));
            match target {
                Some(target) => value = target,
                None => break,
            }
        }
        value.clone()
    }

    fn operation(&mut self, path: &str, method: &str, operation: &Value, shared: &[Value]) {
        let field = |name: &str| {
            operation
                .get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty() && !text.contains('\n'))
        };
        let upper = method.to_uppercase();
        let name = field("summary")
            .or_else(|| field("operationId"))
            .map_or_else(|| format!("{upper} {path}"), str::to_owned);
        let folder = operation
            .pointer("/tags/0")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                path.split('/')
                    .find(|part| {
                        let is_version = part.len() <= 3
                            && part.starts_with('v')
                            && part[1..].chars().all(|c| c.is_ascii_digit());
                        !part.is_empty() && !part.starts_with('{') && *part != "api" && !is_version
                    })
                    .map(str::to_owned)
            });
        let mut request = ApiRequest {
            name,
            method: HttpMethod::parse(method).unwrap_or_default(),
            url: to_url(path),
            ..Default::default()
        };

        // The operation's own parameters replace the shared ones of the same name and place.
        let mut parameters: BTreeMap<(String, String), (usize, Value)> = BTreeMap::new();
        let own = list(operation.get("parameters"));
        for (index, parameter) in shared.iter().chain(&own).enumerate() {
            let parameter = self.resolve(parameter);
            let part = |name: &str| {
                parameter
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            parameters.insert((part("in"), part("name")), (index, parameter));
        }
        let mut parameters: Vec<_> = parameters.into_iter().collect();
        parameters.sort_by_key(|(_, (index, _))| *index);
        let mut form = Vec::new();
        for ((place, name), (_, parameter)) in parameters {
            match place.as_str() {
                "query" => request.params.push(self.key_value(name, &parameter)),
                "header" => {
                    let implied = ["accept", "content-type", "authorization"];
                    if !implied.contains(&name.to_lowercase().as_str()) {
                        request.headers.push(self.key_value(name, &parameter));
                    }
                }
                "path" => {}
                "body" => {
                    if let Some(schema) = parameter.get("schema") {
                        request.body = json_body(&self.example(schema));
                    }
                }
                "formData" if parameter.get("type").and_then(Value::as_str) == Some("file") => {
                    self.skip("arquivo em formulário");
                }
                "formData" => form.push(self.key_value(name, &parameter)),
                "cookie" => self.skip("parâmetro em cookie"),
                other => self.skip(format!("parâmetro em «{other}»")),
            }
        }
        if !form.is_empty() {
            request.body = form_body(&form);
        }
        if let Some(body) = operation.get("requestBody") {
            let body = self.resolve(body);
            self.body(&body, &mut request);
        }
        let security = operation
            .get("security")
            .or_else(|| self.document.get("security"));
        // The first option is enough; an empty one makes the authentication optional.
        let schemes: Vec<String> = security
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .find(|option| !option.is_empty())
            .map(|option| option.keys().cloned().collect())
            .unwrap_or_default();
        for scheme in schemes {
            self.authenticate(&scheme, &mut request);
        }
        self.imported
            .requests
            .push((folder.into_iter().collect(), request));
    }

    fn key_value(&self, name: String, parameter: &Value) -> KeyValue {
        let example = parameter
            .get("example")
            .cloned()
            .or_else(|| first_example(parameter.get("examples")))
            .or_else(|| {
                let schema = self.resolve(parameter.get("schema").unwrap_or(parameter));
                ["example", "default"]
                    .iter()
                    .find_map(|key| schema.get(*key).cloned())
                    .or_else(|| schema.pointer("/enum/0").cloned())
            });
        let value = match example {
            Some(Value::Array(items)) => items.iter().map(text).collect::<Vec<_>>().join(","),
            Some(value) => text(&value).replace(['\n', '\r'], " "),
            None => String::new(),
        };
        // An empty optional parameter would be sent as an empty filter.
        let is_required = parameter.get("required").and_then(Value::as_bool) == Some(true);
        KeyValue {
            name,
            value,
            enabled: is_required,
        }
    }

    fn body(&mut self, body: &Value, request: &mut ApiRequest) {
        let Some(content) = body.get("content").and_then(Value::as_object) else {
            return;
        };
        let find = |wanted: &dyn Fn(&str) -> bool| {
            content
                .iter()
                .find(|(kind, _)| wanted(&kind.to_lowercase()))
                .map(|(_, media)| media)
        };
        let example = |reader: &Self, media: &Value| {
            media
                .get("example")
                .cloned()
                .or_else(|| {
                    let example = first_example(media.get("examples"))?;
                    Some(reader.resolve(&example))
                })
                .or_else(|| media.get("schema").map(|schema| reader.example(schema)))
                .unwrap_or(Value::Null)
        };
        if let Some(media) = find(&|kind| kind.contains("json") || kind == "*/*") {
            request.body = json_body(&example(self, media));
        } else if let Some(media) = find(&|kind| kind.contains("x-www-form-urlencoded")) {
            let fields: Vec<KeyValue> = example(self, media)
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, value)| KeyValue {
                    name: name.clone(),
                    value: text(value),
                    enabled: true,
                })
                .collect();
            request.body = form_body(&fields);
        } else if let Some(media) = find(&|kind| kind.starts_with("text/")) {
            request.body = RequestBody {
                kind: BodyKind::Text,
                content: text(&example(self, media)),
                ..Default::default()
            };
        } else if let Some(kind) = content.keys().next() {
            self.skip(format!("corpo {kind}"));
        }
    }

    fn authenticate(&mut self, name: &str, request: &mut ApiRequest) {
        let scheme = ["/components/securitySchemes/", "/securityDefinitions/"]
            .iter()
            .find_map(|base| {
                let name = name.replace('~', "~0").replace('/', "~1");
                self.document.pointer(&format!("{base}{name}"))
            })
            .map(|scheme| self.resolve(scheme))
            .unwrap_or(Value::Null);
        let part = |name: &str| {
            scheme
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_lowercase()
        };
        let bearer = RequestAuth::Bearer {
            token: "{{token}}".to_owned(),
        };
        match (part("type").as_str(), part("scheme").as_str()) {
            ("http", "basic") | ("basic", _) => {
                request.auth = RequestAuth::Basic {
                    username: "{{username}}".to_owned(),
                    password: "{{password}}".to_owned(),
                };
                self.variable("password");
            }
            ("http", "bearer") | ("oauth2" | "openidconnect", _) => {
                request.auth = bearer;
                self.variable("token");
            }
            ("apikey", _) => {
                let key = scheme
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("X-Api-Key")
                    .to_owned();
                let place = part("in");
                if place == "header" && key.eq_ignore_ascii_case("authorization") {
                    // How Swagger 2 documents describe a bearer token.
                    request.auth = bearer;
                    self.variable("token");
                    return;
                }
                let field = KeyValue {
                    name: key,
                    value: "{{apiKey}}".to_owned(),
                    enabled: true,
                };
                match place.as_str() {
                    "query" => request.params.push(field),
                    "header" => request.headers.push(field),
                    _ => {
                        self.skip("chave de API em cookie");
                        return;
                    }
                }
                self.variable("apiKey");
            }
            (kind, scheme) => self.skip(format!("autenticação {kind} {scheme}").trim().to_owned()),
        }
    }

    /// A secret the user still has to fill in.
    fn variable(&mut self, name: &str) {
        let variables = &mut self.imported.variables;
        if !variables.iter().any(|variable| variable.name == name) {
            variables.push(Variable {
                name: name.to_owned(),
                secret: true,
                ..Default::default()
            });
        }
    }

    fn example(&self, schema: &Value) -> Value {
        self.example_within(schema, MAX_EXAMPLE_DEPTH, &mut MAX_EXAMPLE_VALUES.clone())
    }

    fn example_within(&self, schema: &Value, depth: usize, left: &mut usize) -> Value {
        let schema = self.resolve(schema);
        for key in ["example", "default", "const"] {
            if let Some(value) = schema.get(key) {
                return value.clone();
            }
        }
        if let Some(value) = first_example(schema.get("examples")) {
            return value;
        }
        if let Some(value) = schema.pointer("/enum/0") {
            return value.clone();
        }
        if depth == 0 || *left == 0 {
            return Value::Null;
        }
        *left -= 1;
        for key in ["oneOf", "anyOf"] {
            let options = list(schema.get(key));
            let option = options
                .iter()
                .find(|option| option.get("type").and_then(Value::as_str) != Some("null"));
            if let Some(option) = option {
                return self.example_within(option, depth - 1, left);
            }
        }
        let mut fields = Map::new();
        for part in list(schema.get("allOf")) {
            match self.example_within(&part, depth - 1, left) {
                Value::Object(more) => fields.extend(more),
                Value::Null => {}
                other if schema.get("properties").is_none() => return other,
                _ => {}
            }
        }
        for (name, property) in schema
            .get("properties")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            let resolved = self.resolve(property);
            if resolved.get("readOnly").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            fields.insert(name.clone(), self.example_within(property, depth - 1, left));
        }
        if !fields.is_empty() {
            return Value::Object(fields);
        }
        let kind = match schema.get("type") {
            Some(Value::Array(kinds)) => kinds
                .iter()
                .filter_map(Value::as_str)
                .find(|kind| *kind != "null"),
            Some(kind) => kind.as_str(),
            None => None,
        };
        match kind {
            Some("string") => json!(match schema.get("format").and_then(Value::as_str) {
                Some("date") => "2026-01-31",
                Some("date-time") => "2026-01-31T12:00:00Z",
                Some("uuid") => "00000000-0000-0000-0000-000000000000",
                Some("email") => "pessoa@exemplo.com",
                Some("uri" | "url") => "https://exemplo.com",
                Some(_) | None => "string",
            }),
            Some("integer") => json!(0),
            Some("number") => json!(0.0),
            Some("boolean") => json!(false),
            Some("array") => match schema.get("items") {
                Some(items) => json!([self.example_within(items, depth - 1, left)]),
                None => json!([]),
            },
            Some("object") => json!({}),
            Some(_) | None => Value::Null,
        }
    }
}

/// `examples` is a list in JSON Schema and a map of `{ value }` in OpenAPI.
fn first_example(examples: Option<&Value>) -> Option<Value> {
    match examples? {
        Value::Array(items) => items.first().cloned(),
        Value::Object(named) => named.values().next()?.get("value").cloned(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

fn json_body(example: &Value) -> RequestBody {
    RequestBody {
        kind: BodyKind::Json,
        content: match example {
            Value::Null => String::new(),
            example => serde_json::to_string_pretty(example).unwrap_or_default(),
        },
        ..Default::default()
    }
}

fn form_body(fields: &[KeyValue]) -> RequestBody {
    RequestBody {
        kind: BodyKind::Form,
        content: crate::http::format_key_values(fields, "="),
        ..Default::default()
    }
}

#[cfg(test)]
#[path = "openapi_tests.rs"]
mod tests;
