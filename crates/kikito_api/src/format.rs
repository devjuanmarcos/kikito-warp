//! pt-BR display strings and text exports (cURL, agent messages, timeline).

use serde::de::IgnoredAny;

use super::http::{ApiResponse, PreparedRequest};
use super::model::HttpMethod;
use super::variables::{REDACTED, Scope};

/// Header names whose values never leave the client unredacted.
const SENSITIVE_HEADERS: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "x-api-key",
];
/// JSON keys whose values are redacted in agent messages.
const SENSITIVE_KEYS: [&str; 11] = [
    "password",
    "senha",
    "apikey",
    "api_key",
    "secret",
    "access_token",
    "accesstoken",
    "refresh_token",
    "refreshtoken",
    "id_token",
    "idtoken",
];

pub fn size(bytes: usize) -> String {
    const KB: f64 = 1024.;
    if bytes == 0 {
        "0 B".to_owned()
    } else if (bytes as f64) < KB * KB {
        decimal(bytes as f64 / KB, "KB")
    } else {
        decimal(bytes as f64 / (KB * KB), "MB")
    }
}

fn decimal(value: f64, unit: &str) -> String {
    format!("{value:.1} {unit}").replace('.', ",")
}

pub fn duration(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        decimal(ms as f64 / 1000., "s")
    }
}

/// "agora", "há 3 min", "há 2 h", "ontem", "há 4 dias".
pub fn relative_time(now: i64, at: i64) -> String {
    let seconds = (now - at).max(0);
    match seconds {
        0..=59 => "agora".to_owned(),
        60..=3599 => format!("há {} min", seconds / 60),
        3600..=86_399 => format!("há {} h", seconds / 3600),
        86_400..=172_799 => "ontem".to_owned(),
        _ => format!("há {} dias", seconds / 86_400),
    }
}

/// Indented JSON, or `None` when `text` is not JSON. Only the spacing changes: parsing and
/// writing back would sort the keys and round large numbers.
pub fn pretty_json(text: &str) -> Option<String> {
    serde_json::from_str::<IgnoredAny>(text).ok()?;
    let mut out = String::with_capacity(text.len() * 2);
    let mut depth: usize = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                let mut escaped = false;
                for c in chars.by_ref() {
                    out.push(c);
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        break;
                    }
                }
            }
            '{' | '[' => {
                out.push(c);
                while chars.next_if(char::is_ascii_whitespace).is_some() {}
                if let Some(close) = chars.next_if(|c| matches!(*c, '}' | ']')) {
                    out.push(close);
                } else {
                    depth += 1;
                    break_line(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                break_line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                break_line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_ascii_whitespace() => {}
            c => out.push(c),
        }
    }
    Some(out)
}

fn break_line(out: &mut String, depth: usize) {
    out.push('\n');
    for _ in 0..depth {
        out.push_str("  ");
    }
}

/// Size of the body, saying when it was cut.
pub fn body_size(response: &ApiResponse) -> String {
    let size = size(response.body.len());
    if response.truncated {
        format!("{size} (cortado)")
    } else {
        size
    }
}

/// Path and query of `url`, for compact history rows.
pub fn url_path(url: &str) -> String {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    match without_scheme.find('/') {
        Some(index) => without_scheme[index..].to_owned(),
        None => "/".to_owned(),
    }
}

/// Host shown next to environment names (`localhost:4000`).
pub fn host(url: &str) -> String {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    without_scheme
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn is_sensitive_header(name: &str) -> bool {
    SENSITIVE_HEADERS
        .iter()
        .any(|sensitive| sensitive.eq_ignore_ascii_case(name))
}

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// `curl` command for `prepared`. With `redact`, sensitive headers and secret values are masked.
pub fn curl(prepared: &PreparedRequest, scope: &Scope, redact: bool) -> String {
    let mut parts = vec!["curl".to_owned()];
    if prepared.method != HttpMethod::Get {
        parts.push(format!("-X {}", prepared.method.as_str()));
    }
    let mask = |text: &str| {
        if redact {
            scope.redact(text)
        } else {
            text.to_owned()
        }
    };
    parts.push(shell_quote(&mask(&prepared.url)));
    for (name, value) in &prepared.headers {
        let value = if redact && is_sensitive_header(name) {
            redact_header_value(name, value)
        } else {
            mask(value)
        };
        parts.push(format!("-H {}", shell_quote(&format!("{name}: {value}"))));
    }
    if let Some(body) = &prepared.body {
        let body = if redact {
            scope.redact(&redact_json_keys(body))
        } else {
            body.clone()
        };
        parts.push(format!("--data-raw {}", shell_quote(&body)));
    }
    parts.join(" \\\n  ")
}

/// Masks the credential, keeping the scheme of an authorization (`Bearer`, `Basic`) and the names
/// of the cookies.
fn redact_header_value(name: &str, value: &str) -> String {
    if name.eq_ignore_ascii_case("cookie") {
        return value
            .split(';')
            .map(|pair| match pair.split_once('=') {
                Some((name, _)) => format!("{}={REDACTED}", name.trim()),
                None => REDACTED.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("; ");
    }
    let has_scheme = ["authorization", "proxy-authorization"]
        .iter()
        .any(|header| header.eq_ignore_ascii_case(name));
    match value.split_once(' ') {
        Some((scheme, _)) if has_scheme && !scheme.is_empty() => format!("{scheme} {REDACTED}"),
        Some(_) | None => REDACTED.to_owned(),
    }
}

/// `value` of a response header, to be shown. Of a cookie, only the name and the attributes stay.
pub fn response_header(name: &str, value: &str, scope: &Scope) -> String {
    if !name.eq_ignore_ascii_case("set-cookie") {
        return scope.redact(value);
    }
    let (pair, attributes) = match value.split_once(';') {
        Some((pair, attributes)) => (pair, format!(";{attributes}")),
        None => (value, String::new()),
    };
    match pair.split_once('=') {
        Some((name, _)) => format!("{name}={REDACTED}{attributes}"),
        None => REDACTED.to_owned(),
    }
}

/// Masks the values of password-like keys in a JSON document; other text is returned unchanged.
pub fn redact_json_keys(text: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(text) else {
        return text.to_owned();
    };
    fn walk(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, inner) in map.iter_mut() {
                    let lower = key.to_lowercase();
                    if SENSITIVE_KEYS
                        .iter()
                        .any(|sensitive| lower.contains(sensitive))
                    {
                        *inner = serde_json::Value::String(REDACTED.to_owned());
                    } else {
                        walk(inner);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(walk),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {}
        }
    }
    walk(&mut value);
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.to_owned())
}

/// Like [`redact_json_keys`], in one line and as it came when there is nothing to mask.
pub fn redact_message(text: &str) -> String {
    let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
    match (parse(text), parse(&redact_json_keys(text))) {
        (Some(before), Some(after)) if before != after => after.to_string(),
        (Some(_), Some(_) | None) | (None, _) => text.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatContent {
    #[default]
    RequestAndResponse,
    RequestOnly,
    Curl,
}

impl ChatContent {
    pub const ALL: [ChatContent; 3] = [
        ChatContent::RequestAndResponse,
        ChatContent::RequestOnly,
        ChatContent::Curl,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ChatContent::RequestAndResponse => "Requisição + resposta",
            ChatContent::RequestOnly => "Só requisição",
            ChatContent::Curl => "Como cURL",
        }
    }
}

/// Largest response body pasted into an agent prompt.
const AGENT_BODY_LIMIT: usize = 8 * 1024;

/// Text handed to a coding agent. Secrets are always redacted.
pub fn agent_message(
    content: ChatContent,
    name: &str,
    environment: &str,
    prepared: &PreparedRequest,
    response: Option<&ApiResponse>,
    scope: &Scope,
) -> String {
    let mut out =
        format!("Requisição do cliente de API do Kikito: {name} (variáveis: {environment})\n\n");
    match content {
        ChatContent::Curl => {
            out.push_str("```bash\n");
            out.push_str(&curl(prepared, scope, true));
            out.push_str("\n```\n");
        }
        ChatContent::RequestOnly | ChatContent::RequestAndResponse => {
            out.push_str("```http\n");
            out.push_str(&format!(
                "{} {}\n",
                prepared.method.as_str(),
                scope.redact(&prepared.url)
            ));
            for (header, value) in &prepared.headers {
                let value = if is_sensitive_header(header) {
                    redact_header_value(header, value)
                } else {
                    scope.redact(value)
                };
                out.push_str(&format!("{header}: {value}\n"));
            }
            if let Some(body) = &prepared.body {
                out.push('\n');
                out.push_str(&scope.redact(&redact_json_keys(body)));
                out.push('\n');
            }
            out.push_str("```\n");
        }
    }
    if content == ChatContent::RequestAndResponse
        && let Some(response) = response
    {
        out.push_str(&format!(
            "\nResposta: {} · {} · {}\n```\n",
            response.status_line(),
            duration(response.elapsed_ms),
            body_size(response)
        ));
        if response.is_binary() {
            out.push_str(&format!("(corpo binário, {} bytes)\n", response.body.len()));
        } else {
            let text = scope.redact(&redact_json_keys(&response.text()));
            if text.len() > AGENT_BODY_LIMIT {
                let mut end = AGENT_BODY_LIMIT;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                out.push_str(&text[..end]);
                out.push_str("\n… (cortado)\n");
            } else {
                out.push_str(&text);
                out.push('\n');
            }
        }
        out.push_str("```\n");
    }
    out
}

/// curl-style verbose trace of an exchange, with credentials masked.
pub fn timeline(
    prepared: &PreparedRequest,
    response: &ApiResponse,
    environment: &str,
    scope: &Scope,
) -> String {
    let host = host(&prepared.url);
    let mut lines = vec![
        format!(
            "* Preparando {} {} (variáveis: {environment})",
            prepared.method.as_str(),
            scope.redact(&prepared.url)
        ),
        format!("* Conectado a {host}"),
        format!(
            "> {} {} {}",
            prepared.method.as_str(),
            scope.redact(&url_path(&prepared.url)),
            response.http_version
        ),
        format!("> Host: {host}"),
    ];
    for (name, value) in &prepared.headers {
        let value = if is_sensitive_header(name) {
            redact_header_value(name, value)
        } else {
            scope.redact(value)
        };
        lines.push(format!("> {name}: {value}"));
    }
    for redirect in &response.redirects {
        lines.push(format!(
            "* {} em {}",
            redirect.status,
            scope.redact(&redirect.url)
        ));
    }
    if response.final_url != prepared.url {
        lines.push(format!(
            "* Redirecionado para {}",
            scope.redact(&response.final_url)
        ));
    }
    lines.push(format!(
        "< {} {}",
        response.http_version,
        response.status_line()
    ));
    for (name, value) in &response.headers {
        lines.push(format!("< {name}: {}", response_header(name, value, scope)));
    }
    lines.push(format!(
        "* Resposta recebida em {} ({})",
        duration(response.elapsed_ms),
        body_size(response)
    ));
    lines.join("\n")
}

#[cfg(test)]
#[path = "format_tests.rs"]
mod tests;
