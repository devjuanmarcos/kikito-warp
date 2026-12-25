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

use super::cookies::CookieJar;
use super::graphql;
use super::model::{ApiRequest, BodyKind, HttpMethod, RequestAuth};
use super::variables::Scope;

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Larger bodies are cut here instead of filling the memory.
pub const BODY_LIMIT: usize = 10 * 1024 * 1024;
const MAX_REDIRECTS: usize = 10;

/// A request with every variable substituted, ready to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    /// Variables referenced but not defined in the active environment.
    pub undefined: Vec<String>,
}

impl PreparedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// Resolves `{{variables}}`, query parameters, auth and the body of `request`.
pub fn prepare(request: &ApiRequest, scope: &Scope) -> Result<PreparedRequest, String> {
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
    // Otherwise an empty address would turn the first part of the path into the host.
    if raw_url.starts_with('/') {
        return Err(format!(
            "A URL ficou sem servidor: {}. Preencha baseUrl nas variáveis ou use o endereço \
             completo.",
            request.url.trim()
        ));
    }
    let with_scheme = if raw_url.contains("://") {
        raw_url
    } else {
        format!("http://{raw_url}")
    };
    let mut url = url::Url::parse(&with_scheme)
        .map_err(|error| format!("URL inválida ({error}): {with_scheme}"))?;
    let is_socket = request.method == HttpMethod::Ws;
    let scheme = match (url.scheme(), is_socket) {
        ("ws" | "wss", false) => {
            return Err("Para abrir um endereço ws:// ou wss://, escolha o método WS.".to_owned());
        }
        ("http", true) => Some("ws"),
        ("https", true) => Some("wss"),
        ("ws" | "wss", true) | (_, false) => None,
        (scheme, true) => {
            return Err(format!("Um WebSocket não abre em um endereço {scheme}://."));
        }
    };
    if let Some(scheme) = scheme {
        url.set_scheme(scheme)
            .map_err(|()| format!("URL inválida: {with_scheme}"))?;
    }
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
        // The token comes when the request is sent, and the secret may not be needed for it.
        RequestAuth::OAuth2(config) => {
            if !has_header(&headers, "authorization") {
                for text in [
                    &config.authorize_url,
                    &config.token_url,
                    &config.client_id,
                    &config.scope,
                    &config.audience,
                ] {
                    resolve(text);
                }
            }
        }
    }

    let body = match request.body.kind {
        BodyKind::None => None,
        // It goes later, as many times as the user wants.
        BodyKind::Json | BodyKind::Text | BodyKind::Form | BodyKind::Graphql if is_socket => None,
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
        BodyKind::Graphql => {
            let query = resolve(&request.body.content);
            Some(graphql::body(&query, &resolve(&request.body.variables))?)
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
pub fn parse_key_values(text: &str, separator: char) -> Vec<super::model::KeyValue> {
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
pub fn format_key_values(values: &[super::model::KeyValue], separator: &str) -> String {
    values
        .iter()
        .map(|value| {
            let prefix = if value.enabled { "" } else { "# " };
            format!("{prefix}{}{separator}{}", value.name, value.value)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A response that only pointed to another address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Redirect {
    pub status: u16,
    pub url: String,
    pub set_cookies: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiResponse {
    pub status: u16,
    pub reason: String,
    pub http_version: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The body went past [`BODY_LIMIT`] and the rest was not downloaded.
    pub truncated: bool,
    pub elapsed_ms: u64,
    pub final_url: String,
    /// Followed before this response, in order.
    pub redirects: Vec<Redirect>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub attributes: String,
}

impl ApiResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn content_type(&self) -> &str {
        self.header("content-type").unwrap_or_default()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Option<Value> {
        serde_json::from_slice(&self.body).ok()
    }

    pub fn is_binary(&self) -> bool {
        let content_type = self.content_type().to_ascii_lowercase();
        let textual = content_type.is_empty()
            || content_type.starts_with("text/")
            || content_type.contains("json")
            || content_type.contains("xml")
            || content_type.contains("javascript")
            || content_type.contains("x-www-form-urlencoded");
        !textual || std::str::from_utf8(&self.body).is_err()
    }

    pub fn status_line(&self) -> String {
        if self.reason.is_empty() {
            self.status.to_string()
        } else {
            format!("{} {}", self.status, self.reason)
        }
    }

    /// Each address that set cookies, in order, with its `Set-Cookie` headers.
    pub(crate) fn cookie_steps(&self) -> Vec<(&str, Vec<&str>)> {
        let own = self
            .headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("set-cookie"))
            .map(|(_, value)| value.as_str());
        self.redirects
            .iter()
            .map(|redirect| {
                let headers = redirect.set_cookies.iter().map(String::as_str).collect();
                (redirect.url.as_str(), headers)
            })
            .chain([(self.final_url.as_str(), own.collect())])
            .filter(|(_, headers): &(&str, Vec<&str>)| !headers.is_empty())
            .collect()
    }

    /// Cookies set by this response and by the redirects before it.
    pub fn cookies(&self) -> Vec<Cookie> {
        let own = self
            .headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("set-cookie"))
            .map(|(_, value)| value);
        self.redirects
            .iter()
            .flat_map(|redirect| &redirect.set_cookies)
            .chain(own)
            .filter_map(|value| {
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
pub enum StatusClass {
    Informational,
    Success,
    Redirect,
    ClientError,
    ServerError,
}

impl StatusClass {
    pub fn of(status: u16) -> Self {
        match status {
            0..=199 => StatusClass::Informational,
            200..=299 => StatusClass::Success,
            300..=399 => StatusClass::Redirect,
            400..=499 => StatusClass::ClientError,
            _ => StatusClass::ServerError,
        }
    }
}

pub(crate) fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            // `execute` follows them, to keep the cookies of each step.
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("KikitoTerminal-API/1.0")
            .build()
            .unwrap_or_default()
    })
}

fn reqwest_method(method: HttpMethod) -> reqwest::Method {
    match method {
        // A handshake is a GET.
        HttpMethod::Get | HttpMethod::Ws => reqwest::Method::GET,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
        HttpMethod::Head => reqwest::Method::HEAD,
        HttpMethod::Options => reqwest::Method::OPTIONS,
    }
}

/// Whether a header says who the user is, or belongs to one host only.
pub fn is_credential_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(name.as_str(), "host" | "cookie" | "cookie2")
        || name.ends_with("key")
        || [
            "auth",
            "token",
            "secret",
            "password",
            "session",
            "credential",
            "signature",
        ]
        .iter()
        .any(|mark| name.contains(mark))
}

/// The request a redirect asks for, or `None` when `status` and `location` don't ask for one.
fn redirected(
    request: &PreparedRequest,
    status: u16,
    location: Option<&str>,
) -> Option<PreparedRequest> {
    let becomes_get = match status {
        301 | 302 => request.method == HttpMethod::Post,
        303 => request.method != HttpMethod::Head,
        307 | 308 => false,
        _ => return None,
    };
    let from = url::Url::parse(&request.url).ok()?;
    let to = from.join(location?).ok()?;
    if !matches!(to.scheme(), "http" | "https") {
        return None;
    }
    let mut next = request.clone();
    if to.origin() != from.origin() {
        next.headers.retain(|(name, _)| !is_credential_header(name));
    }
    if becomes_get {
        next.method = HttpMethod::Get;
        next.body = None;
        next.headers.retain(|(name, _)| {
            let name = name.to_ascii_lowercase();
            !name.starts_with("content-") && name != "transfer-encoding"
        });
    }
    next.url = to.to_string();
    Some(next)
}

/// Adds `chunk` to `body` up to `limit`; returns whether something was left out.
pub(crate) fn append_up_to(body: &mut Vec<u8>, chunk: &[u8], limit: usize) -> bool {
    let room = limit.saturating_sub(body.len());
    if chunk.len() <= room {
        body.extend_from_slice(chunk);
        return false;
    }
    body.extend_from_slice(&chunk[..room]);
    // Half a character at the end would make a text look binary.
    if let Err(error) = std::str::from_utf8(body)
        && error.error_len().is_none()
    {
        let end = error.valid_up_to();
        body.truncate(end);
    }
    true
}

async fn send_once(
    request: &PreparedRequest,
    cookies: Option<&str>,
    timeout: Duration,
) -> Result<reqwest::Response, reqwest::Error> {
    let mut builder = client()
        .request(reqwest_method(request.method), &request.url)
        .timeout(timeout);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some(cookies) = cookies {
        builder = builder.header("Cookie", cookies);
    }
    if let Some(body) = &request.body {
        builder = builder.body(body.clone());
    }
    builder.send().await
}

/// Sends `prepared`. Runs inside a Tokio context through `async_compat`, so it can be spawned on
/// the app's background executor.
pub async fn execute(prepared: PreparedRequest) -> Result<ApiResponse, String> {
    execute_within(prepared, REQUEST_TIMEOUT).await
}

/// [`execute`] with another limit for the whole exchange, redirects included.
pub async fn execute_within(
    prepared: PreparedRequest,
    timeout: Duration,
) -> Result<ApiResponse, String> {
    execute_with_cookies(prepared, timeout, None, 0).await
}

/// [`execute_within`] sending the cookies of `jar` and keeping there the ones received, at each
/// step. A `Cookie` header in `prepared` goes instead of them.
pub(crate) async fn execute_with_cookies(
    prepared: PreparedRequest,
    timeout: Duration,
    mut jar: Option<&mut CookieJar>,
    now: i64,
) -> Result<ApiResponse, String> {
    if prepared.method == HttpMethod::Ws {
        return Err("Uma requisição WS abre um WebSocket e não é enviada como HTTP.".to_owned());
    }
    async_compat::Compat::new(async move {
        let started = Instant::now();
        let mut request = prepared;
        let mut redirects = Vec::new();
        let (mut response, headers) = loop {
            let remaining = timeout.saturating_sub(started.elapsed());
            let address = url::Url::parse(&request.url).ok();
            let cookies = address
                .as_ref()
                .filter(|_| request.header("cookie").is_none())
                .and_then(|address| jar.as_ref()?.header_for(address, now));
            let response = send_once(&request, cookies.as_deref(), remaining)
                .await
                .map_err(|error| describe_error(error, timeout))?;
            let headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .map(|(name, value)| {
                    (
                        name.as_str().to_owned(),
                        String::from_utf8_lossy(value.as_bytes()).into_owned(),
                    )
                })
                .collect();
            if let (Some(jar), Some(address)) = (jar.as_deref_mut(), &address) {
                for (_, value) in headers.iter().filter(|(name, _)| name == "set-cookie") {
                    jar.receive(value, address, now);
                }
            }
            let location = headers
                .iter()
                .find(|(name, _)| name == "location")
                .map(|(_, value)| value.as_str());
            let status = response.status().as_u16();
            let Some(next) = redirected(&request, status, location) else {
                break (response, headers);
            };
            if redirects.len() == MAX_REDIRECTS {
                return Err("Redirecionamentos demais.".to_owned());
            }
            redirects.push(Redirect {
                status,
                url: request.url,
                set_cookies: headers
                    .into_iter()
                    .filter(|(name, _)| name == "set-cookie")
                    .map(|(_, value)| value)
                    .collect(),
            });
            request = next;
        };
        let status = response.status();
        let http_version = format!("{:?}", response.version());
        let final_url = response.url().to_string();
        let mut body = Vec::new();
        let mut truncated = false;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| describe_error(error, timeout))?
        {
            if append_up_to(&mut body, &chunk, BODY_LIMIT) {
                truncated = true;
                break;
            }
        }
        Ok(ApiResponse {
            status: status.as_u16(),
            reason: status.canonical_reason().unwrap_or_default().to_owned(),
            http_version,
            headers,
            body,
            truncated,
            elapsed_ms: started.elapsed().as_millis() as u64,
            final_url,
            redirects,
        })
    })
    .await
}

pub(crate) fn describe_error(error: reqwest::Error, timeout: Duration) -> String {
    if error.is_timeout() {
        format!("Tempo esgotado: sem resposta em {} s.", timeout.as_secs())
    } else if error.is_connect() {
        let host = error
            .url()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default();
        format!("Não foi possível conectar a {host}. O servidor está rodando?")
    } else {
        // The message goes to the history file, and the address may carry a secret.
        let error = error.without_url();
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
