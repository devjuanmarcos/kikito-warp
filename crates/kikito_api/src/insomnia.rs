//! Insomnia import: v4 JSON and v5 YAML exports.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use anyhow::{Result, bail};
use serde_json::{Map, Value};

use crate::model::{
    ApiRequest, BodyKind, HttpMethod, KeyValue, RequestAuth, RequestBody, Variable,
};
use crate::postman::{Imported, ImportedEnvironment};
use crate::routes::to_url;
use crate::secrets::{has_token, is_secret_name};
use crate::variables::{Segment, referenced_names, segments, value_to_text};

/// How deep a variable may refer to others before it is taken as a circle.
const MAX_EXPANSIONS: usize = 8;
/// Variables that refer to each other several times grow at every step.
const MAX_VALUE_BYTES: usize = 64 * 1024;

/// Whether `document` is an export this module reads.
pub fn is_insomnia(document: &Value) -> bool {
    is_v5(document) || (document.get("resources").is_some_and(Value::is_array) && is_v4(document))
}

fn is_v5(document: &Value) -> bool {
    ["collection", "spec", "environment"].iter().any(|kind| {
        text(document, "type")
            .strip_prefix(kind)
            .is_some_and(|rest| rest.starts_with(".insomnia.rest/"))
    })
}

fn is_v4(document: &Value) -> bool {
    text(document, "_type") == "export" || document.get("__export_format").is_some()
}

pub fn import(document: &Value) -> Result<Imported> {
    if !is_insomnia(document) {
        bail!("não parece uma exportação do Insomnia (v4 ou v5)");
    }
    let mut reader = Reader::default();
    if is_v5(document) {
        reader.workspace(document);
        reader.imported.name = text(document, "name").trim().to_owned();
    } else {
        let format = document.get("__export_format").and_then(Value::as_i64);
        if let Some(format) = format.filter(|format| *format < 4) {
            bail!("exportação do Insomnia v{format} não é lida: exporte de novo como v4 ou v5");
        }
        let workspaces = workspaces(list(document, "resources"));
        let is_single = workspaces
            .iter()
            .filter(|workspace| !list(workspace, "collection").is_empty())
            .count()
            <= 1;
        for workspace in &workspaces {
            let name = name_of(workspace);
            if reader.imported.name.is_empty() {
                reader.imported.name = name.clone();
            }
            if !is_single {
                reader.path.push(name);
            }
            reader.workspace(workspace);
            reader.path.clear();
        }
    }
    if reader.imported.name.is_empty() {
        reader.imported.name = "Coleção importada".to_owned();
    }
    Ok(reader.finish())
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

fn list<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value
        .get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn flag(value: &Value, field: &str) -> bool {
    value.get(field).and_then(Value::as_bool).unwrap_or(false)
}

fn name_of(item: &Value) -> String {
    match text(item, "name").trim() {
        "" => "Sem nome".to_owned(),
        name => name.replace(['\n', '\r'], " "),
    }
}

/// The flat list of a v4 export as the tree v5 uses.
fn workspaces(resources: &[Value]) -> Vec<Value> {
    let ids: HashSet<&str> = resources.iter().map(|item| text(item, "_id")).collect();
    let mut children: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    let mut roots = Vec::new();
    for item in resources {
        let parent = text(item, "parentId");
        if text(item, "_type") == "workspace" {
            roots.push(item);
        } else if ids.contains(parent) {
            children.entry(parent).or_default().push(item);
        } else {
            // Part of a workspace may be exported without it.
            children.entry("").or_default().push(item);
        }
    }
    let mut workspaces: Vec<Value> = roots
        .into_iter()
        .map(|root| workspace(root, text(root, "_id"), &children))
        .collect();
    if children.contains_key("") {
        workspaces.push(workspace(&Value::Object(Map::new()), "", &children));
    }
    workspaces
}

fn workspace(item: &Value, id: &str, children: &BTreeMap<&str, Vec<&Value>>) -> Value {
    let mut workspace = item.clone();
    let environments: Vec<Value> = children
        .get(id)
        .into_iter()
        .flatten()
        .filter(|child| text(child, "_type") == "environment")
        .map(|base| {
            let mut environment = (*base).clone();
            let own = children.get(text(base, "_id")).into_iter().flatten();
            environment["subEnvironments"] = own.map(|child| (*child).clone()).collect();
            environment
        })
        .collect();
    workspace["collection"] = nested(id, children).into();
    workspace["environments"] = environments.into();
    workspace
}

fn nested(id: &str, children: &BTreeMap<&str, Vec<&Value>>) -> Vec<Value> {
    children
        .get(id)
        .into_iter()
        .flatten()
        .filter(|child| text(child, "_type") != "environment")
        .map(|child| {
            let mut child = (*child).clone();
            if text(&child, "_type") == "request_group" {
                child["children"] = nested(text(&child, "_id"), children).into();
            }
            child
        })
        .collect()
}

enum Kind {
    Folder,
    Request,
    /// What there is no equivalent for, with the name the user sees.
    Unsupported(&'static str),
    Ignored,
}

fn kind(item: &Value) -> Kind {
    match text(item, "_type") {
        "request_group" => return Kind::Folder,
        "request" => return Kind::Request,
        "grpc_request" => return Kind::Unsupported("requisições gRPC"),
        "websocket_request" => return Kind::Unsupported("requisições WebSocket"),
        "socketio_request" => return Kind::Unsupported("requisições Socket.IO"),
        "unit_test" => return Kind::Unsupported("testes"),
        "" => {}
        _ => return Kind::Ignored,
    }
    let id = item
        .pointer("/meta/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if item.get("children").is_some() {
        Kind::Folder
    } else if item.get("reflectionApi").is_some() || item.get("protoMethodName").is_some() {
        Kind::Unsupported("requisições gRPC")
    } else if item.get("method").is_some() {
        Kind::Request
    } else if id.starts_with("socketio-req") || item.get("eventListeners").is_some() {
        Kind::Unsupported("requisições Socket.IO")
    } else if item.get("url").is_some() {
        Kind::Unsupported("requisições WebSocket")
    } else {
        Kind::Folder
    }
}

fn sort_key(item: &Value) -> f64 {
    item.get("metaSortKey")
        .or_else(|| item.pointer("/meta/sortKey"))
        .and_then(Value::as_f64)
        .unwrap_or_default()
}

/// What requests take from the folders above them.
#[derive(Clone, Default)]
struct Inherited<'a> {
    auth: Option<&'a Value>,
    headers: Vec<&'a Value>,
}

impl<'a> Inherited<'a> {
    fn within(&self, item: &'a Value) -> Self {
        let mut inherited = self.clone();
        inherited.auth = own_auth(item).or(inherited.auth);
        inherited.headers.extend(list(item, "headers"));
        inherited
    }
}

/// The authentication written in `item`, or `None` when it uses its folder's.
fn own_auth(item: &Value) -> Option<&Value> {
    item.get("authentication")
        .filter(|auth| !text(auth, "type").is_empty())
}

/// Variables of one environment, before the ones they refer to are filled in.
#[derive(Clone, Default)]
struct Variables {
    values: BTreeMap<String, String>,
    secret: BTreeSet<String>,
}

#[derive(Default)]
struct Reader {
    imported: Imported,
    path: Vec<String>,
    base: Variables,
    environments: Vec<(String, Variables)>,
}

impl Reader {
    fn workspace(&mut self, workspace: &Value) {
        self.count_scripts(workspace);
        for _ in list(workspace, "testSuites") {
            self.imported.skip("testes");
        }
        let environments = match workspace.get("environments") {
            Some(Value::Array(environments)) => environments.as_slice(),
            Some(environment @ Value::Object(_)) => std::slice::from_ref(environment),
            Some(_) | None => &[],
        };
        for base in environments {
            let variables = self.variables(base);
            self.add_to_base(variables);
            for environment in list(base, "subEnvironments") {
                let variables = self.variables(environment);
                self.add_environment(name_of(environment), variables);
            }
        }
        let inherited = Inherited::default().within(workspace);
        self.items(list(workspace, "collection"), &inherited);
    }

    fn items(&mut self, items: &[Value], inherited: &Inherited) {
        let mut items: Vec<&Value> = items.iter().collect();
        items.sort_by(|a, b| sort_key(a).total_cmp(&sort_key(b)));
        for (index, item) in items.into_iter().enumerate() {
            match kind(item) {
                Kind::Folder => {
                    self.count_scripts(item);
                    if let Some(data) = item.get("environment").filter(|data| data.is_object()) {
                        let mut variables = Variables::default();
                        self.flatten("", data, &mut variables);
                        self.mark_confidential(item, &mut variables);
                        self.add_to_base(variables);
                    }
                    self.path.push(name_of(item));
                    self.items(list(item, "children"), &inherited.within(item));
                    self.path.pop();
                }
                Kind::Request => {
                    self.count_scripts(item);
                    let mut request = self.request(item, inherited);
                    request.seq = Some(index as i32 + 1);
                    self.imported.requests.push((self.path.clone(), request));
                }
                Kind::Unsupported(what) => self.imported.skip(what),
                Kind::Ignored => {}
            }
        }
    }

    fn count_scripts(&mut self, item: &Value) {
        let scripts = [
            item.get("preRequestScript"),
            item.get("afterResponseScript"),
            item.pointer("/scripts/preRequest"),
            item.pointer("/scripts/afterResponse"),
        ];
        for script in scripts.into_iter().flatten().filter_map(Value::as_str) {
            if !script.trim().is_empty() {
                self.imported.skip("scripts");
            }
        }
    }

    fn request(&mut self, item: &Value, inherited: &Inherited) -> ApiRequest {
        let method = text(item, "method").trim();
        let method = HttpMethod::parse(method).unwrap_or_else(|| {
            if !method.is_empty() {
                self.imported.skip(format!("método {method}"));
            }
            HttpMethod::default()
        });
        let url = self.template(text(item, "url").trim());
        // Insomnia takes `localhost:3000/x` as http.
        let has_origin = url.is_empty() || url.starts_with(['/', '{']) || url.contains("://");
        let url = if has_origin {
            url
        } else {
            format!("http://{url}")
        };
        let has_examples = list(item, "pathParameters")
            .iter()
            .any(|parameter| !text(parameter, "value").is_empty());
        if has_examples {
            self.imported.skip("valores dos parâmetros de caminho");
        }

        let mut headers: Vec<KeyValue> = Vec::new();
        let own = list(item, "headers").iter();
        for header in inherited.headers.iter().copied().chain(own) {
            let Some(header) = self.key_value(header) else {
                continue;
            };
            headers.retain(|known| !known.name.eq_ignore_ascii_case(&header.name));
            headers.push(header);
        }
        let mut request = ApiRequest {
            name: name_of(item),
            method,
            url: to_url(&url),
            params: self.key_values(list(item, "parameters")),
            headers,
            body: self.body(item.get("body")),
            ..Default::default()
        };
        if let Some(auth) = own_auth(item).or(inherited.auth) {
            self.authenticate(&mut request, auth);
        }
        request
    }

    fn key_values(&mut self, values: &[Value]) -> Vec<KeyValue> {
        values
            .iter()
            .filter_map(|value| self.key_value(value))
            .collect()
    }

    fn key_value(&mut self, entry: &Value) -> Option<KeyValue> {
        let name = self.template(text(entry, "name").trim());
        (!name.is_empty()).then(|| KeyValue {
            name,
            value: entry
                .get("value")
                .filter(|value| !value.is_null())
                .map(|value| self.template(&value_to_text(value)))
                .unwrap_or_default()
                .replace(['\n', '\r'], " "),
            enabled: !flag(entry, "disabled"),
        })
    }

    fn body(&mut self, body: Option<&Value>) -> RequestBody {
        let Some(body) = body else {
            return RequestBody::default();
        };
        let mime = text(body, "mimeType").to_lowercase();
        if mime.starts_with("multipart/") {
            self.imported.skip("corpo multipart");
            return RequestBody::default();
        }
        if !text(body, "fileName").is_empty() {
            self.imported.skip("corpo de arquivo");
            return RequestBody::default();
        }
        if mime.contains("x-www-form-urlencoded") && body.get("params").is_some() {
            let fields = self.key_values(list(body, "params"));
            return RequestBody {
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
            };
        }
        let content = self.template(text(body, "text"));
        if content.trim().is_empty() {
            return RequestBody::default();
        }
        if mime.contains("graphql")
            && let Ok(body) = serde_json::from_str::<Value>(&content)
            && let Some(query) = body.get("query").and_then(Value::as_str)
        {
            let variables = match body.get("variables") {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(text)) => text.clone(),
                Some(variables) => serde_json::to_string_pretty(variables).unwrap_or_default(),
            };
            return RequestBody {
                kind: BodyKind::Graphql,
                content: query.to_owned(),
                variables,
            };
        }
        let is_json = mime.contains("json")
            || mime.contains("graphql")
            || serde_json::from_str::<Value>(&content)
                .is_ok_and(|value| value.is_object() || value.is_array());
        RequestBody {
            kind: if is_json {
                BodyKind::Json
            } else {
                BodyKind::Text
            },
            content,
            ..Default::default()
        }
    }

    fn authenticate(&mut self, request: &mut ApiRequest, auth: &Value) {
        if flag(auth, "disabled") {
            return;
        }
        let mut field = |name: &str| self.template(text(auth, name).trim());
        match text(auth, "type") {
            "none" => {}
            "basic" => {
                request.auth = RequestAuth::Basic {
                    username: field("username"),
                    password: field("password"),
                };
            }
            "bearer" => {
                let (token, prefix) = (field("token"), field("prefix"));
                if prefix.is_empty() || prefix.eq_ignore_ascii_case("bearer") {
                    request.auth = RequestAuth::Bearer { token };
                } else {
                    let value = format!("{prefix} {token}");
                    request.headers.push(KeyValue::new("Authorization", &value));
                }
            }
            "apikey" => {
                let (name, value) = (field("key"), field("value"));
                if name.is_empty() {
                    return;
                }
                match text(auth, "addTo") {
                    "queryParams" => request.params.push(KeyValue::new(&name, &value)),
                    "cookie" => {
                        let cookie = format!("{name}={value}");
                        request.headers.push(KeyValue::new("Cookie", &cookie));
                    }
                    _ => request.headers.push(KeyValue::new(&name, &value)),
                }
            }
            kind => self.imported.skip(format!("autenticação {kind}")),
        }
    }

    fn variables(&mut self, environment: &Value) -> Variables {
        let mut variables = Variables::default();
        if let Some(data) = environment.get("data") {
            self.flatten("", data, &mut variables);
        }
        self.mark_confidential(environment, &mut variables);
        variables
    }

    /// Private environments never leave the computer in Insomnia, so none of their values may go
    /// to a versioned file.
    fn mark_confidential(&self, item: &Value, variables: &mut Variables) {
        let is_private = flag(item, "isPrivate")
            || item
                .pointer("/meta/isPrivate")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        if is_private {
            variables.secret.extend(variables.values.keys().cloned());
        }
        let confidential = list(item, "confidentialKeys").iter();
        for name in confidential.filter_map(Value::as_str) {
            variables.secret.insert(variable_name(name));
        }
    }

    /// `{"api": {"url": …}}` is used as `{{ _.api.url }}`, so it becomes the variable `api.url`.
    fn flatten(&mut self, prefix: &str, data: &Value, variables: &mut Variables) {
        for (name, value) in data.as_object().into_iter().flatten() {
            let name = variable_name(&format!("{prefix}{name}"));
            if let Value::Object(_) = value {
                self.flatten(&format!("{name}."), value, variables);
                continue;
            }
            let value = match value {
                Value::Null => String::new(),
                value => self.template(&value_to_text(value)),
            };
            if is_secret_name(&name) || name.starts_with("vault.") || has_token(&value) {
                variables.secret.insert(name.clone());
            }
            variables.values.insert(name, value);
        }
    }

    fn add_to_base(&mut self, variables: Variables) {
        for (name, value) in variables.values {
            match self.base.values.get(&name) {
                Some(known) if *known != value => {
                    self.imported.skip("variáveis repetidas com outro valor");
                }
                Some(_) => {}
                None => {
                    self.base.values.insert(name, value);
                }
            }
        }
        self.base.secret.extend(variables.secret);
    }

    fn add_environment(&mut self, name: String, variables: Variables) {
        let base = if name.eq_ignore_ascii_case("base") {
            format!("{name} (Insomnia)")
        } else {
            name
        };
        let name = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base} {n}")))
            .find(|name| {
                let is_same = |known: &str| known.eq_ignore_ascii_case(name);
                !self.environments.iter().any(|(known, _)| is_same(known))
            })
            .unwrap_or(base);
        self.environments.push((name, variables));
    }

    /// `text` with Insomnia's references written as `{{name}}`.
    fn template(&mut self, text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("{{").into_iter().chain(rest.find("{%")).min() {
            let is_tag = rest[start..].starts_with("{%");
            let after = &rest[start + 2..];
            let Some(end) = after.find(if is_tag { "%}" } else { "}}" }) else {
                break;
            };
            out.push_str(&rest[..start]);
            let inner = after[..end].trim_matches(|c: char| c.is_whitespace() || c == '-');
            let name = if is_tag {
                let tag = inner.split_whitespace().next().unwrap_or("tag");
                self.imported.skip(format!("tag {{% {tag} %}}"));
                format!("insomnia-{}", variable_name(tag))
            } else {
                let (name, filter) = match inner.split_once('|') {
                    Some((name, filter)) => (name.trim(), Some(filter.trim())),
                    None => (inner, None),
                };
                if let Some(filter) = filter {
                    self.imported.skip(format!("filtro {filter}"));
                }
                variable_name(name)
            };
            out.push_str(&format!("{{{{{name}}}}}"));
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        out
    }

    fn finish(mut self) -> Imported {
        self.imported.variables = resolved(&self.base, &self.base);
        for (name, own) in &self.environments {
            let mut all = self.base.clone();
            all.values.extend(own.values.clone());
            all.secret.extend(own.secret.clone());
            let mut variables = resolved(own, &all);
            // A variable of Base changes here when it is made of one this environment replaces.
            for variable in resolved(&self.base, &all) {
                let is_same = self.imported.variables.contains(&variable);
                if !is_same && !own.values.contains_key(&variable.name) {
                    variables.push(variable);
                }
            }
            self.imported.environments.push(ImportedEnvironment {
                name: name.clone(),
                variables,
            });
        }
        self.imported
    }
}

/// `_.api.url`, `_['api url']` and `api.url` as a name the API tab accepts.
fn variable_name(expression: &str) -> String {
    let expression = expression.trim();
    let expression = expression.strip_prefix('_').map_or(expression, |rest| {
        if rest.starts_with(['.', '[']) {
            rest
        } else {
            expression
        }
    });
    let mut name = String::new();
    for c in expression.chars() {
        match c {
            '[' => name.push('.'),
            ']' | '"' | '\'' => {}
            c if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') => name.push(c),
            _ => name.push('-'),
        }
    }
    let name = name.trim_matches(['.', '-']);
    if name.is_empty() { "variavel" } else { name }.to_owned()
}

/// The variables of `own` with the ones they refer to, taken from `all`, already in their values:
/// the API tab does not resolve a variable inside another.
fn resolved(own: &Variables, all: &Variables) -> Vec<Variable> {
    own.values
        .iter()
        .map(|(name, value)| {
            let mut value = value.clone();
            let mut is_secret = all.secret.contains(name);
            for _ in 0..MAX_EXPANSIONS {
                let names = referenced_names(&value);
                if !names.iter().any(|name| all.values.contains_key(name)) {
                    break;
                }
                is_secret |= names.iter().any(|name| all.secret.contains(name));
                value = segments(&value)
                    .into_iter()
                    .map(|segment| match segment {
                        Segment::Text(text) => text,
                        Segment::Variable(name) => all
                            .values
                            .get(&name)
                            .cloned()
                            .unwrap_or_else(|| format!("{{{{{name}}}}}")),
                    })
                    .collect();
                if value.len() > MAX_VALUE_BYTES {
                    break;
                }
            }
            Variable {
                name: name.clone(),
                value,
                secret: is_secret,
                ..Default::default()
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "insomnia_tests.rs"]
mod tests;
