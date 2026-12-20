//! Request, environment and history types stored under `.kikito/api/` in the project folder.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum HttpMethod {
    #[default]
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub(crate) const ALL: [HttpMethod; 7] = [
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
        HttpMethod::Options,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Head => "HEAD",
            HttpMethod::Options => "OPTIONS",
        }
    }

    pub(crate) fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|method| method.as_str().eq_ignore_ascii_case(value.trim()))
    }

    /// Whether the method conventionally carries a request body.
    pub(crate) fn sends_body(self) -> bool {
        match self {
            HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch | HttpMethod::Delete => true,
            HttpMethod::Get | HttpMethod::Head | HttpMethod::Options => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct KeyValue {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) value: String,
    #[serde(default = "enabled_default", skip_serializing_if = "is_true")]
    pub(crate) enabled: bool,
}

impl KeyValue {
    #[cfg(test)]
    pub(crate) fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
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
pub(crate) enum RequestAuth {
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
}

impl RequestAuth {
    pub(crate) fn is_none(&self) -> bool {
        matches!(self, RequestAuth::None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BodyKind {
    #[default]
    None,
    Json,
    Text,
    /// `application/x-www-form-urlencoded`, written as one `name=value` per line.
    Form,
}

impl BodyKind {
    pub(crate) const ALL: [BodyKind; 4] = [
        BodyKind::None,
        BodyKind::Json,
        BodyKind::Text,
        BodyKind::Form,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            BodyKind::None => "Sem corpo",
            BodyKind::Json => "JSON",
            BodyKind::Text => "Texto",
            BodyKind::Form => "Formulário",
        }
    }

    pub(crate) fn content_type(self) -> Option<&'static str> {
        match self {
            BodyKind::None => None,
            BodyKind::Json => Some("application/json"),
            BodyKind::Text => Some("text/plain; charset=utf-8"),
            BodyKind::Form => Some("application/x-www-form-urlencoded"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RequestBody {
    #[serde(rename = "type", default)]
    pub(crate) kind: BodyKind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) content: String,
}

impl RequestBody {
    pub(crate) fn is_empty(&self) -> bool {
        self.kind == BodyKind::None && self.content.is_empty()
    }
}

/// One request file (`<folder>/<slug>.yaml`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ApiRequest {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) method: HttpMethod,
    #[serde(default)]
    pub(crate) url: String,
    /// Sort key inside the folder; requests without one follow, ordered by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) seq: Option<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) params: Vec<KeyValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) headers: Vec<KeyValue>,
    #[serde(default, skip_serializing_if = "RequestAuth::is_none")]
    pub(crate) auth: RequestAuth,
    #[serde(default, skip_serializing_if = "RequestBody::is_empty")]
    pub(crate) body: RequestBody,
    /// One assertion per line, see `assertions`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) tests: String,
    /// Agent that created the request (for example "Claude"), shown as a badge in the tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) created_by: Option<String>,
}

impl ApiRequest {
    pub(crate) fn new(name: impl Into<String>) -> Self {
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
pub(crate) struct RequestRef {
    pub(crate) folder: String,
    pub(crate) file: String,
}

impl RequestRef {
    pub(crate) fn new(folder: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            folder: folder.into(),
            file: file.into(),
        }
    }

    /// `folder/file`, the identifier chained variables and history entries refer to.
    pub(crate) fn key(&self) -> String {
        if self.folder.is_empty() {
            self.file.clone()
        } else {
            format!("{}/{}", self.folder, self.file)
        }
    }

    pub(crate) fn from_key(key: &str) -> Self {
        match key.rsplit_once('/') {
            Some((folder, file)) => Self::new(folder, file),
            None => Self::new("", key),
        }
    }

    pub(crate) fn relative_path(&self) -> String {
        format!("{}.yaml", self.key())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StoredRequest {
    pub(crate) reference: RequestRef,
    pub(crate) request: ApiRequest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    /// Path relative to the collection, `/`-separated; empty for the root.
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) requests: Vec<StoredRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Collection {
    pub(crate) name: String,
    /// Directory name under `.kikito/api/`.
    pub(crate) slug: String,
    pub(crate) folders: Vec<Folder>,
    pub(crate) environments: Vec<Environment>,
}

impl Collection {
    pub(crate) fn request(&self, reference: &RequestRef) -> Option<&StoredRequest> {
        self.folders
            .iter()
            .filter(|folder| folder.path == reference.folder)
            .flat_map(|folder| folder.requests.iter())
            .find(|stored| stored.reference == *reference)
    }

    #[cfg(test)]
    pub(crate) fn request_count(&self) -> usize {
        self.folders
            .iter()
            .map(|folder| folder.requests.len())
            .sum()
    }

    pub(crate) fn environment(&self, id: &str) -> Option<&Environment> {
        self.environments.iter().find(|env| env.id == id)
    }

    pub(crate) fn base_environment(&self) -> Option<&Environment> {
        self.environment(BASE_ENVIRONMENT_ID)
    }
}

pub(crate) const BASE_ENVIRONMENT_ID: &str = "base";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Environment {
    /// File stem under `environments/`; `base` is inherited by every other environment.
    #[serde(skip)]
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) color: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) variables: Vec<Variable>,
}

impl Environment {
    pub(crate) fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            color: None,
            variables: Vec::new(),
        }
    }

    pub(crate) fn is_base(&self) -> bool {
        self.id == BASE_ENVIRONMENT_ID
    }

    pub(crate) fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables.iter().find(|variable| variable.name == name)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Variable {
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) value: String,
    /// The value lives in the app's secure storage; the file only names the variable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) from: Option<ChainedSource>,
}

impl Variable {
    pub(crate) fn kind(&self) -> VariableKind {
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
pub(crate) enum VariableKind {
    Manual,
    Secret,
    Chained,
}

impl VariableKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            VariableKind::Manual => "manual",
            VariableKind::Secret => "segredo do Cofre",
            VariableKind::Chained => "resposta encadeada",
        }
    }
}

/// Value extracted from the last response of another request of the collection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ChainedSource {
    /// `folder/file` of the source request.
    pub(crate) request: String,
    /// Simple JSONPath such as `$.token` or `$.data[0].id`.
    pub(crate) path: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum HistorySource {
    #[default]
    User,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HistoryEntry {
    pub(crate) method: HttpMethod,
    /// URL as written, before variable substitution, so secrets never reach the history file.
    pub(crate) url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    pub(crate) elapsed_ms: u64,
    /// Unix seconds.
    pub(crate) at: i64,
    pub(crate) environment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) request: Option<String>,
    #[serde(default)]
    pub(crate) source: HistorySource,
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
