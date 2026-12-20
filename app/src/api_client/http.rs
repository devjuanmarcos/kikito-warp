//! Turns a stored request into a concrete HTTP request and runs it.
//!
//! Requests go through `reqwest` directly rather than `http_client`: the latter adds Warp headers
//! and, on the OSS channel, refuses any host other than loopback, which an API client cannot live
//! with.

use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose;
use instant::Instant;
use serde_json::Value;

use super::model::{ApiRequest, BodyKind, HttpMethod, RequestAuth};
use super::variables::Scope;

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// A request with every variable substituted, ready to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreparedRequest {
    pub(crate) method: HttpMethod,
    pub(crate) url: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Option<String>,
    /// Variables referenced but not defined in the active environment.
    pub(crate) undefined: Vec<String>,
}

impl PreparedRequest {
    #[cfg(test)]
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Resolves `{{variables}}`, query parameters, auth and the body of `request`.
pub(crate) fn prepare(request: &ApiRequest, scope: &Scope) -> Result<PreparedRequest, String> {
    let mut undefined: Vec<String> = Vec::new();
    let mut resolve = |text: &str| {
        let substituted = scope.substitute(text);
        for name in substituted.undefined {
            if !undefined.contains(&name) {
                undefined.push(name);
            }
        }
        substituted.text
    };

    let raw_url = resolve(request.url.trim());
    if raw_url.is_empty() {
        return Err("Digite a URL da requisição.".to_owned());
    }
    let with_scheme = if raw_url.contains("://") {
        raw_url
    } else {
        format!("http://{raw_url}")
    };
    let mut url = url::Url::parse(&with_scheme)
        .map_err(|error| format!("URL inválida ({error}): {with_scheme}"))?;
    let params: Vec<(String, String)> = request
        .params
        .iter()
        .filter(|param| param.enabled && !param.name.trim().is_empty())
        .map(|param| (resolve(param.name.trim()), resolve(&param.value)))
        .collect();
    if !params.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (name, value) in &params {
            pairs.append_pair(name, value);
        }
    }

    let mut headers: Vec<(String, String)> = request
        .headers
        .iter()
        .filter(|header| header.enabled && !header.name.trim().is_empty())
        .map(|header| (resolve(header.name.trim()), resolve(&header.value)))
        .collect();
    let has_header = |headers: &[(String, String)], name: &str| {
        headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    };
    match &request.auth {
        RequestAuth::None => {}
        RequestAuth::Bearer { token } => {
            if !has_header(&headers, "authorization") {
                headers.push((
                    "Authorization".to_owned(),
                    format!("Bearer {}", resolve(token)),
                ));
            }
        }
        RequestAuth::Basic { username, password } => {
            if !has_header(&headers, "authorization") {
                let credentials = format!("{}:{}", resolve(username), resolve(password));
                headers.push((
                    "Authorization".to_owned(),
                    format!("Basic {}", general_purpose::STANDARD.encode(credentials)),
                ));
            }
        }
    }

    let body = match request.body.kind {
        BodyKind::None => None,
        BodyKind::Json | BodyKind::Text => Some(resolve(&request.body.content)),
        BodyKind::Form => {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for line in request.body.content.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let (name, value) = line.split_once('=').unwrap_or((line, ""));
                serializer.append_pair(&resolve(name.trim()), &resolve(value.trim()));
            }
            Some(serializer.finish())
        }
    };
    if body.is_some()
        && let Some(content_type) = request.body.kind.content_type()
        && !has_header(&headers, "content-type")
    {
        headers.push(("Content-Type".to_owned(), content_type.to_owned()));
    }

    Ok(PreparedRequest {
        method: request.method,
        url: url.to_string(),
        headers,
        body,
        undefined,
    })
}

/// Parses `Name: value` lines (one header per line). Lines starting with `#` or `//` are kept but
/// disabled, so a header can be switched off without deleting it.
pub(crate) fn parse_key_values(text: &str, separator: char) -> Vec<super::model::KeyValue> {
    text.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (enabled, rest) = if let Some(rest) = trimmed.strip_prefix("//") {
                (false, rest.trim_start())
            } else if let Some(rest) = trimmed.strip_prefix('#') {
                (false, rest.trim_start())
            } else {
                (true, trimmed)
            };
            let (name, value) = rest.split_once(separator).unwrap_or((rest, ""));
            let name = name.trim();
            (!name.is_empty()).then(|| super::model::KeyValue {
                name: name.to_owned(),
                value: value.trim().to_owned(),
                enabled,
            })
        })
        .collect()
}

/// Inverse of [`parse_key_values`].
pub(crate) fn format_key_values(values: &[super::model::KeyValue], separator: &str) -> String {
    values
        .iter()
        .map(|value| {
            let prefix = if value.enabled { "" } else { "# " };
            format!("{prefix}{}{separator}{}", value.name, value.value)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ApiResponse {
    pub(crate) status: u16,
    pub(crate) reason: String,
    pub(crate) http_version: String,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
    pub(crate) elapsed_ms: u64,
    pub(crate) final_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cookie {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) attributes: String,
}

impl ApiResponse {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn content_type(&self) -> &str {
        self.header("content-type").unwrap_or_default()
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub(crate) fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub(crate) fn is_binary(&self) -> bool {
        let content_type = self.content_type().to_ascii_lowercase();
        let textual = content_type.is_empty()
            || content_type.starts_with("text/")
            || content_type.contains("json")
            || content_type.contains("xml")
            || content_type.contains("javascript")
            || content_type.contains("x-www-form-urlencoded");
        !textual || std::str::from_utf8(&self.body).is_err()
    }

    pub(crate) fn status_line(&self) -> String {
        if self.reason.is_empty() {
            self.status.to_string()
        } else {
            format!("{} {}", self.status, self.reason)
        }
    }

    pub(crate) fn cookies(&self) -> Vec<Cookie> {
        self.headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("set-cookie"))
            .filter_map(|(_, value)| {
                let (pair, attributes) = value.split_once(';').unwrap_or((value, ""));
                let (name, value) = pair.split_once('=')?;
                Some(Cookie {
                    name: name.trim().to_owned(),
                    value: value.trim().to_owned(),
                    attributes: attributes.trim().to_owned(),
                })
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusClass {
    Informational,
    Success,
    Redirect,
    ClientError,
    ServerError,
}

impl StatusClass {
    pub(crate) fn of(status: u16) -> Self {
        match status {
            0..=199 => StatusClass::Informational,
            200..=299 => StatusClass::Success,
            300..=399 => StatusClass::Redirect,
            400..=499 => StatusClass::ClientError,
            _ => StatusClass::ServerError,
        }
    }
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .user_agent("KikitoTerminal-API/1.0")
            .build()
            .unwrap_or_default()
    })
}

fn reqwest_method(method: HttpMethod) -> reqwest::Method {
    match method {
        HttpMethod::Get => reqwest::Method::GET,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
        HttpMethod::Head => reqwest::Method::HEAD,
        HttpMethod::Options => reqwest::Method::OPTIONS,
    }
}

/// Sends `prepared`. Runs inside a Tokio context through `async_compat`, so it can be spawned on
/// the app's background executor.
pub(crate) async fn execute(prepared: PreparedRequest) -> Result<ApiResponse, String> {
    async_compat::Compat::new(async move {
        let mut builder = client().request(reqwest_method(prepared.method), &prepared.url);
        for (name, value) in &prepared.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        if let Some(body) = prepared.body {
            builder = builder.body(body);
        }
        let started = Instant::now();
        let response = builder.send().await.map_err(describe_error)?;
        let status = response.status();
        let http_version = format!("{:?}", response.version());
        let final_url = response.url().to_string();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let body = response.bytes().await.map_err(describe_error)?.to_vec();
        Ok(ApiResponse {
            status: status.as_u16(),
            reason: status.canonical_reason().unwrap_or_default().to_owned(),
            http_version,
            headers,
            body,
            elapsed_ms: started.elapsed().as_millis() as u64,
            final_url,
        })
    })
    .await
}

fn describe_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        format!(
            "Tempo esgotado: sem resposta em {} s.",
            REQUEST_TIMEOUT.as_secs()
        )
    } else if error.is_connect() {
        let host = error
            .url()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        format!("Não foi possível conectar a {host}. O servidor está rodando?")
    } else if error.is_redirect() {
        "Redirecionamentos demais.".to_owned()
    } else {
        let mut message = error.to_string();
        let mut source = std::error::Error::source(&error);
        while let Some(inner) = source {
            message.push_str(": ");
            message.push_str(&inner.to_string());
            source = inner.source();
        }
        message
    }
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
