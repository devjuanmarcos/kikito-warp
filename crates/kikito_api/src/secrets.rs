//! Keeps passwords and tokens out of the versioned files: what an agent writes literally becomes
//! a secret variable, with its value in `.kikito/api/.local`.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::http::is_credential_header;
use crate::model::{ApiRequest, BASE_ENVIRONMENT_ID, BodyKind, Collection, KeyValue, RequestAuth};
use crate::variables::{ChainedValues, Segment, referenced_names, segments};

const MIN_KNOWN_SECRET: usize = 8;

/// Tokens recognized by their shape, wherever they are.
static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?",
        r"|\b(?:sk|pk|rk)[-_](?:live|test|proj|ant)[-_][A-Za-z0-9_-]{12,}",
        r"|\bsk-[A-Za-z0-9]{20,}",
        r"|\bgh[pousr]_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"|\bglpat-[A-Za-z0-9_-]{16,}",
        r"|\bxox[abprs]-[A-Za-z0-9-]{10,}",
        r"|\bAKIA[0-9A-Z]{16}\b",
        r"|\bAIza[0-9A-Za-z_-]{35}",
        r"|-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
    ))
    .expect("static pattern")
});

/// `"name": "value"` or `"name": 123` in a JSON body, which may not parse because of variables.
static JSON_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""((?:[^"\\]|\\.)*)"(\s*:\s*)(?:"((?:[^"\\]|\\.)*)"|(-?[0-9][0-9.]*))"#)
        .expect("static pattern")
});

/// `name: "value"` in a GraphQL query.
static GRAPHQL_ARGUMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([A-Za-z_][A-Za-z0-9_]*)(\s*:\s*)"((?:[^"\\]|\\.)+)""#).expect("static pattern")
});

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(://[^/?#:@\s{}]*:)([^/?#@\s]+)@").expect("static pattern"));

/// The words of `accessToken`, `access_token` or `access-token`, in lowercase.
fn words(name: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut previous = ' ';
    for c in name.chars() {
        if !c.is_alphanumeric() {
            previous = ' ';
            continue;
        }
        let starts = previous == ' ' || (c.is_uppercase() && !previous.is_uppercase());
        if starts || words.is_empty() {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.extend(c.to_lowercase());
        }
        previous = c;
    }
    words
}

/// Whether a field, parameter or variable with this name holds a credential.
pub fn is_secret_name(name: &str) -> bool {
    let words = words(name);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let is_password =
        |word: &str| matches!(word, "password" | "passwd" | "pwd" | "senha" | "passphrase");
    if words.iter().any(|word| is_password(word)) {
        return words.iter().all(|word| {
            is_password(word)
                || matches!(
                    *word,
                    "confirm"
                        | "confirmation"
                        | "confirmar"
                        | "confirmacao"
                        | "current"
                        | "old"
                        | "new"
                        | "atual"
                        | "antiga"
                        | "nova"
                )
        }) || words.last().is_some_and(|word| is_password(word));
    }
    match words.as_slice() {
        [] => false,
        [
            ..,
            "page" | "next" | "cursor" | "continuation" | "cancellation",
            "token",
        ] => false,
        [
            ..,
            "api" | "access" | "private" | "secret" | "encryption" | "signing",
            "key",
        ] => true,
        [.., last] => matches!(
            *last,
            "token" | "secret" | "segredo" | "apikey" | "credential" | "credentials" | "jwt"
        ),
    }
}

/// Whether `text` has a token recognized by its shape.
pub fn has_token(text: &str) -> bool {
    TOKENS.is_match(text)
}

/// Example values that stand for a secret without being one.
fn is_placeholder(value: &str) -> bool {
    let value = value.trim();
    let lower = value.to_lowercase();
    value.is_empty()
        || value
            .chars()
            .all(|c| matches!(c, '*' | '•' | 'x' | 'X' | '.'))
        || (value.starts_with('<') && value.ends_with('>'))
        || matches!(
            lower.as_str(),
            "string"
                | "token"
                | "password"
                | "senha"
                | "secret"
                | "your-token"
                | "your_token"
                | "seu-token"
                | "changeme"
                | "todo"
        )
}

/// Secrets of one collection while requests and variables are being written to it.
pub struct Vault {
    /// Names of variables, defined or only referred to.
    taken: HashSet<String>,
    /// Secret variables of Base.
    declared: HashSet<String>,
    /// Values of Base.
    values: Vec<(String, String)>,
    created: Vec<String>,
    stored: Vec<(String, String)>,
}

impl Vault {
    pub fn new(collection: &Collection, local: &ChainedValues) -> Self {
        let variables = collection.environments.iter().flat_map(|environment| {
            environment
                .variables
                .iter()
                .map(|variable| variable.name.clone())
        });
        let declared = collection
            .base_environment()
            .into_iter()
            .flat_map(|base| &base.variables)
            .filter(|variable| variable.secret)
            .map(|variable| variable.name.clone())
            .collect();
        Self {
            taken: variables.collect(),
            declared,
            values: local
                .values
                .get(BASE_ENVIRONMENT_ID)
                .into_iter()
                .flatten()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            created: Vec::new(),
            stored: Vec::new(),
        }
    }

    /// Secret variables Base needs now and did not have.
    pub fn created(&self) -> &[String] {
        &self.created
    }

    /// `(variable, value)` pairs of Base to store out of the versioned files.
    pub fn stored(&self) -> &[(String, String)] {
        &self.stored
    }

    /// Reserves the names `request` refers to, so no literal value takes one of them.
    pub fn reserve(&mut self, name: &str) {
        self.taken.insert(name.to_owned());
    }

    /// Takes every credential written in `request` out of it.
    pub fn protect(&mut self, request: &mut ApiRequest) {
        for name in names_used(request) {
            self.reserve(&name);
        }
        match &mut request.auth {
            RequestAuth::None => {}
            RequestAuth::Bearer { token } => *token = self.replace(token, "token"),
            RequestAuth::Basic { password, .. } => *password = self.replace(password, "password"),
            RequestAuth::OAuth2(config) => {
                config.client_secret = self.replace(&config.client_secret, "clientSecret");
            }
        }
        for header in &mut request.headers {
            if !is_credential_header(&header.name) || header.name.eq_ignore_ascii_case("host") {
                continue;
            }
            header.value = match header.value.split_once(' ') {
                Some((scheme, credential)) if header.name.eq_ignore_ascii_case("authorization") => {
                    format!("{scheme} {}", self.replace(credential.trim(), "token"))
                }
                Some(_) | None => {
                    let hint = header.name.to_lowercase();
                    self.replace(&header.value, &hint)
                }
            };
        }
        for param in &mut request.params {
            if is_secret_name(&param.name) {
                param.value = self.replace(&param.value, &param.name);
            }
        }
        request.url = self.protect_url(&request.url);
        request.body.content = match request.body.kind {
            BodyKind::None | BodyKind::Text => request.body.content.clone(),
            BodyKind::Json => self.protect_json(&request.body.content),
            BodyKind::Form => self.protect_pairs(&request.body.content, '\n'),
            BodyKind::Graphql => {
                request.body.variables = self.protect_json(&request.body.variables);
                self.protect_graphql(&request.body.content)
            }
        };
        for text in free_text(request) {
            *text = self.protect_text(text);
        }
    }

    /// Replaces tokens recognized by their shape and values already known to be secret.
    pub fn protect_text(&mut self, text: &str) -> String {
        let mut out = TOKENS
            .replace_all(text, |found: &regex::Captures<'_>| {
                self.replace(&found[0], "token")
            })
            .into_owned();
        for (name, value) in &self.values {
            if value.len() >= MIN_KNOWN_SECRET && out.contains(value.as_str()) {
                out = out.replace(value.as_str(), &format!("{{{{{name}}}}}"));
            }
        }
        out
    }

    fn protect_url(&mut self, url: &str) -> String {
        let url = URL_PASSWORD
            .replace_all(url, |found: &regex::Captures<'_>| {
                format!("{}{}@", &found[1], self.replace(&found[2], "password"))
            })
            .into_owned();
        match url.split_once('?') {
            Some((address, query)) => format!("{address}?{}", self.protect_pairs(query, '&')),
            None => url,
        }
    }

    fn protect_pairs(&mut self, text: &str, separator: char) -> String {
        let pairs: Vec<String> = text
            .split(separator)
            .map(|pair| match pair.split_once('=') {
                Some((name, value)) if is_secret_name(name.trim_start_matches(['#', ' '])) => {
                    let hint = name.trim_start_matches(['#', ' ']).trim().to_owned();
                    format!("{name}={}", self.replace(value.trim(), &hint))
                }
                Some(_) | None => pair.to_owned(),
            })
            .collect();
        pairs.join(&separator.to_string())
    }

    fn protect_json(&mut self, text: &str) -> String {
        JSON_FIELD
            .replace_all(text, |found: &regex::Captures<'_>| {
                let name = &found[1];
                if !is_secret_name(name) {
                    return found[0].to_owned();
                }
                // The value is kept as written, escapes included: it goes back between quotes.
                match (found.get(3), found.get(4)) {
                    (Some(value), _) => format!(
                        "\"{name}\"{}\"{}\"",
                        &found[2],
                        self.replace(value.as_str(), name)
                    ),
                    (None, Some(number)) => format!(
                        "\"{name}\"{}{}",
                        &found[2],
                        self.replace(number.as_str(), name)
                    ),
                    (None, None) => found[0].to_owned(),
                }
            })
            .into_owned()
    }

    fn protect_graphql(&mut self, text: &str) -> String {
        GRAPHQL_ARGUMENT
            .replace_all(text, |found: &regex::Captures<'_>| {
                if !is_secret_name(&found[1]) {
                    return found[0].to_owned();
                }
                let value = self.replace(&found[3], &found[1]);
                format!("{}{}\"{value}\"", &found[1], &found[2])
            })
            .into_owned()
    }

    /// `text` with a secret variable in the place of everything written literally.
    fn replace(&mut self, text: &str, hint: &str) -> String {
        if text.trim().is_empty() {
            return text.to_owned();
        }
        segments(text)
            .into_iter()
            .map(|segment| match segment {
                Segment::Text(literal) if literal.trim().is_empty() => literal,
                Segment::Text(literal) => {
                    format!("{{{{{}}}}}", self.variable_for(&literal, hint))
                }
                Segment::Variable(name) => format!("{{{{{name}}}}}"),
            })
            .collect()
    }

    fn variable_for(&mut self, value: &str, hint: &str) -> String {
        let hint: String = hint
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        if is_placeholder(value) {
            if !self.taken.contains(&hint) {
                self.create(&hint);
            }
            return hint;
        }
        if let Some((name, _)) = self.values.iter().find(|(_, known)| known == value) {
            return name.clone();
        }
        let has_value = |vault: &Self, name: &str| vault.values.iter().any(|(n, _)| n == name);
        let name = std::iter::once(hint.clone())
            .chain((2..).map(|n| format!("{hint}-{n}")))
            .find(|name| {
                !has_value(self, name)
                    && (!self.taken.contains(name) || self.declared.contains(name))
            })
            .unwrap_or(hint);
        if !self.declared.contains(&name) {
            self.create(&name);
        }
        self.values.push((name.clone(), value.to_owned()));
        self.stored.push((name.clone(), value.to_owned()));
        name
    }

    fn create(&mut self, name: &str) {
        self.taken.insert(name.to_owned());
        self.declared.insert(name.to_owned());
        self.created.push(name.to_owned());
    }
}

fn free_text(request: &mut ApiRequest) -> Vec<&mut String> {
    let fields = request.params.iter_mut().chain(&mut request.headers);
    [
        &mut request.name,
        &mut request.url,
        &mut request.body.content,
        &mut request.body.variables,
        &mut request.tests,
    ]
    .into_iter()
    .chain(fields.flat_map(|field: &mut KeyValue| [&mut field.name, &mut field.value]))
    .collect()
}

/// Variables `request` refers to, in order of first use.
pub fn names_used(request: &ApiRequest) -> Vec<String> {
    let fields = request.params.iter().chain(&request.headers);
    let mut names: Vec<String> = Vec::new();
    for name in [&request.url, &request.body.content, &request.body.variables]
        .into_iter()
        .chain(request.auth.texts())
        .chain(
            fields
                .filter(|field| field.enabled)
                .flat_map(|field| [&field.name, &field.value]),
        )
        .flat_map(|text| referenced_names(text))
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
#[path = "secrets_tests.rs"]
mod tests;
