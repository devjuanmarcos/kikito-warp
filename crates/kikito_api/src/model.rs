//! Request, environment and history types stored under `.kikito/api/` in the project folder.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
    /// Not a method: opens a WebSocket, and the body is a message to send.
    Ws,
}

impl HttpMethod {
    pub const ALL: [HttpMethod; 8] = [
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
        HttpMethod::Options,
        HttpMethod::Ws,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Head => "HEAD",
            HttpMethod::Options => "OPTIONS",
            HttpMethod::Ws => "WS",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|method| method.as_str().eq_ignore_ascii_case(value.trim()))
    }

    /// Whether the method conventionally carries a request body.
    pub fn sends_body(self) -> bool {
        match self {
            HttpMethod::Post
            | HttpMethod::Put
            | HttpMethod::Patch
            | HttpMethod::Delete
            | HttpMethod::Ws => true,
            HttpMethod::Get | HttpMethod::Head | HttpMethod::Options => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyValue {
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "enabled_default", skip_serializing_if = "is_true")]
    pub enabled: bool,
}

impl KeyValue {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            enabled: true,
        }
    }
}

fn enabled_default() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum RequestAuth {
    #[default]
    None,
    Bearer {
        #[serde(default)]
        token: String,
    },
    Basic {
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
    },
    OAuth2(OAuth2Config),
}

impl RequestAuth {
    pub fn is_none(&self) -> bool {
        matches!(self, RequestAuth::None)
    }

    /// Everything written in it, where variables may be.
    pub fn texts(&self) -> Vec<&String> {
        match self {
            RequestAuth::None => Vec::new(),
            RequestAuth::Bearer { token } => vec![token],
            RequestAuth::Basic { username, password } => vec![username, password],
            RequestAuth::OAuth2(config) => vec![
                &config.authorize_url,
                &config.token_url,
                &config.client_id,
                &config.client_secret,
                &config.scope,
                &config.audience,
                &config.redirect_url,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OAuth2Grant {
    /// The user signs in with the browser. Always with PKCE.
    #[default]
    AuthorizationCode,
    ClientCredentials,
}

impl OAuth2Grant {
    pub const ALL: [OAuth2Grant; 2] = [
        OAuth2Grant::AuthorizationCode,
        OAuth2Grant::ClientCredentials,
    ];

    pub fn label(self) -> &'static str {
        match self {
            OAuth2Grant::AuthorizationCode => "Código com PKCE",
            OAuth2Grant::ClientCredentials => "Credenciais do cliente",
        }
    }
}

/// How the client secret goes to the token endpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OAuth2ClientAuth {
    #[default]
    Header,
    Body,
}

impl OAuth2ClientAuth {
    pub const ALL: [OAuth2ClientAuth; 2] = [OAuth2ClientAuth::Header, OAuth2ClientAuth::Body];

    pub fn label(self) -> &'static str {
        match self {
            OAuth2ClientAuth::Header => "Header",
            OAuth2ClientAuth::Body => "Corpo",
        }
    }
}

/// How to get a token. The token itself never goes to the request file, see `oauth`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuth2Config {
    #[serde(default)]
    pub grant: OAuth2Grant,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub authorize_url: String,
    #[serde(default)]
    pub token_url: String,
    #[serde(default)]
    pub client_id: String,
    /// Empty for a public client.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub client_secret: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audience: String,
    /// Loopback address the browser goes back to. Without a port, or empty, a free one is used.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub redirect_url: String,
    #[serde(default)]
    pub client_auth: OAuth2ClientAuth,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Text,
    /// `application/x-www-form-urlencoded`, written as one `name=value` per line.
    Form,
    /// The query, with its variables in [`RequestBody::variables`].
    Graphql,
}

impl BodyKind {
    pub const ALL: [BodyKind; 5] = [
        BodyKind::None,
        BodyKind::Json,
        BodyKind::Text,
        BodyKind::Form,
        BodyKind::Graphql,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BodyKind::None => "Sem corpo",
            BodyKind::Json => "JSON",
            BodyKind::Text => "Texto",
            BodyKind::Form => "Formulário",
            BodyKind::Graphql => "GraphQL",
        }
    }

    pub fn content_type(self) -> Option<&'static str> {
        match self {
            BodyKind::None => None,
            BodyKind::Json | BodyKind::Graphql => Some("application/json"),
            BodyKind::Text => Some("text/plain; charset=utf-8"),
            BodyKind::Form => Some("application/x-www-form-urlencoded"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestBody {
    #[serde(rename = "type", default)]
    pub kind: BodyKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content: String,
    /// JSON object. Only with [`BodyKind::Graphql`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variables: String,
}

impl RequestBody {
    pub fn is_empty(&self) -> bool {
        self.kind == BodyKind::None && self.content.is_empty()
    }
}

/// One request file (`<folder>/<slug>.yaml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiRequest {
    pub name: String,
    #[serde(default)]
    pub method: HttpMethod,
    #[serde(default)]
    pub url: String,
    /// Sort key inside the folder; requests without one follow, ordered by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<KeyValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<KeyValue>,
    #[serde(default, skip_serializing_if = "RequestAuth::is_none")]
    pub auth: RequestAuth,
    #[serde(default, skip_serializing_if = "RequestBody::is_empty")]
    pub body: RequestBody,
    /// One assertion per line, see `assertions`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tests: String,
    /// Agent that created the request (for example "Claude"), shown as a badge in the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
}

impl ApiRequest {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            url: "{{baseUrl}}/".to_owned(),
            ..Default::default()
        }
    }
}

/// Where a request lives: folder path relative to the collection (empty for the root) and the
/// file stem.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestRef {
    pub folder: String,
    pub file: String,
}

impl RequestRef {
    pub fn new(folder: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            folder: folder.into(),
            file: file.into(),
        }
    }

    /// `folder/file`, the identifier chained variables and history entries refer to.
    pub fn key(&self) -> String {
        if self.folder.is_empty() {
            self.file.clone()
        } else {
            format!("{}/{}", self.folder, self.file)
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key.rsplit_once('/') {
            Some((folder, file)) => Self::new(folder, file),
            None => Self::new("", key),
        }
    }

    pub fn relative_path(&self) -> String {
        format!("{}.yaml", self.key())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredRequest {
    pub reference: RequestRef,
    pub request: ApiRequest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Path relative to the collection, `/`-separated; empty for the root.
    pub path: String,
    pub name: String,
    pub requests: Vec<StoredRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    /// Directory name under `.kikito/api/`.
    pub slug: String,
    pub folders: Vec<Folder>,
    pub environments: Vec<Environment>,
}

impl Collection {
    pub fn request(&self, reference: &RequestRef) -> Option<&StoredRequest> {
        self.folders
            .iter()
            .filter(|folder| folder.path == reference.folder)
            .flat_map(|folder| folder.requests.iter())
            .find(|stored| stored.reference == *reference)
    }

    #[cfg(test)]
    pub fn request_count(&self) -> usize {
        self.folders
            .iter()
            .map(|folder| folder.requests.len())
            .sum()
    }

    pub fn environment(&self, id: &str) -> Option<&Environment> {
        self.environments.iter().find(|env| env.id == id)
    }

    pub fn base_environment(&self) -> Option<&Environment> {
        self.environment(BASE_ENVIRONMENT_ID)
    }

    /// Environment in use until someone picks another one. A base with an address of its own goes
    /// before the others, which are likely to be production.
    pub fn default_environment(&self) -> Option<&Environment> {
        self.environment("local")
            .or_else(|| {
                self.base_environment().filter(|base| {
                    base.variable("baseUrl")
                        .is_some_and(|url| !url.value.is_empty())
                })
            })
            .or_else(|| self.environments.iter().find(|env| !env.is_base()))
            .or_else(|| self.environments.first())
    }

    pub fn requests(&self) -> impl Iterator<Item = &StoredRequest> {
        self.folders.iter().flat_map(|folder| &folder.requests)
    }
}

pub const BASE_ENVIRONMENT_ID: &str = "base";
/// Given to new environments, in turns.
pub const ENVIRONMENT_COLORS: [&str; 5] = ["#5FCB8E", "#F0C062", "#19AAD8", "#C9A2F2", "#F0705F"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    /// File stem under `environments/`; `base` is inherited by every other environment.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
}

impl Environment {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            color: None,
            variables: Vec::new(),
        }
    }

    pub fn is_base(&self) -> bool {
        self.id == BASE_ENVIRONMENT_ID
    }

    pub fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables.iter().find(|variable| variable.name == name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// The value lives in the app's secure storage; the file only names the variable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<ChainedSource>,
}

impl Variable {
    pub fn kind(&self) -> VariableKind {
        if self.secret {
            VariableKind::Secret
        } else if self.from.is_some() {
            VariableKind::Chained
        } else {
            VariableKind::Manual
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariableKind {
    Manual,
    Secret,
    Chained,
}

impl VariableKind {
    pub fn label(self) -> &'static str {
        match self {
            VariableKind::Manual => "manual",
            VariableKind::Secret => "segredo do Cofre",
            VariableKind::Chained => "resposta encadeada",
        }
    }
}

/// Value extracted from the last response of another request of the collection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainedSource {
    /// `folder/file` of the source request.
    pub request: String,
    /// Simple JSONPath such as `$.token` or `$.data[0].id`.
    pub path: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistorySource {
    #[default]
    User,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub method: HttpMethod,
    /// URL as written, before variable substitution, so secrets never reach the history file.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub elapsed_ms: u64,
    /// Unix seconds.
    pub at: i64,
    pub environment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    #[serde(default)]
    pub source: HistorySource,
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
