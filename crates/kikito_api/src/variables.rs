//! `{{variable}}` substitution with Base inheritance, secret redaction and the small JSONPath
//! subset chained variables use.

use std::collections::HashMap;

use serde_json::Value;

use super::model::{Environment, VariableKind};

pub const REDACTED: &str = "••••••";
/// Shorter values that are not secret variables, like `1` in a cookie, are too common in any
/// text to be masked everywhere.
const MIN_HIDDEN: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Text(String),
    Variable(String),
}

/// Splits `text` into literal runs and `{{name}}` references. Names may contain letters, digits,
/// `_`, `-` and `.`; anything else between braces stays literal.
pub fn segments(text: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut literal = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let name = after[..end].trim();
        if is_variable_name(name) {
            literal.push_str(&rest[..start]);
            if !literal.is_empty() {
                out.push(Segment::Text(std::mem::take(&mut literal)));
            }
            out.push(Segment::Variable(name.to_owned()));
        } else {
            literal.push_str(&rest[..start + 2 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    literal.push_str(rest);
    if !literal.is_empty() {
        out.push(Segment::Text(literal));
    }
    out
}

fn is_variable_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Distinct variable names referenced by `text`, in order of first use.
pub fn referenced_names(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for segment in segments(text) {
        if let Segment::Variable(name) = segment
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedVariable {
    pub name: String,
    /// `None` when a secret or chained variable has no value yet.
    pub value: Option<String>,
    pub kind: VariableKind,
    /// Name of the environment that defines the variable.
    pub origin: String,
    pub inherited: bool,
}

/// Variables visible in the active environment, Base first and overridden by the active one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scope {
    variables: Vec<ResolvedVariable>,
    /// Secrets that are not variables, such as the token of a login.
    hidden: Vec<String>,
}

/// Values that do not live in environment files.
pub trait ValueSource {
    fn secret(&self, environment_id: &str, name: &str) -> Option<String>;
    /// Current value of a chained variable, captured from a response in the active environment.
    fn chained(&self, name: &str) -> Option<String>;
}

impl Scope {
    pub fn build(
        base: Option<&Environment>,
        active: Option<&Environment>,
        source: &dyn ValueSource,
    ) -> Self {
        let mut variables: Vec<ResolvedVariable> = Vec::new();
        let active_is_base = active.is_some_and(Environment::is_base);
        let layers = [base, active.filter(|_| !active_is_base)];
        for (layer_index, environment) in layers.into_iter().enumerate() {
            let Some(environment) = environment else {
                continue;
            };
            let inherited = layer_index == 0 && !active_is_base && active.is_some();
            for variable in &environment.variables {
                let value = match variable.kind() {
                    VariableKind::Manual => Some(variable.value.clone()),
                    VariableKind::Secret => source.secret(&environment.id, &variable.name),
                    VariableKind::Chained => source
                        .chained(&variable.name)
                        .or_else(|| (!variable.value.is_empty()).then(|| variable.value.clone())),
                };
                let resolved = ResolvedVariable {
                    name: variable.name.clone(),
                    value,
                    kind: variable.kind(),
                    origin: environment.name.clone(),
                    inherited,
                };
                match variables.iter_mut().find(|v| v.name == variable.name) {
                    Some(existing) => *existing = resolved,
                    None => variables.push(resolved),
                }
            }
        }
        Self {
            variables,
            hidden: Vec::new(),
        }
    }

    /// Makes [`redact`](Self::redact) mask `value` too.
    pub fn hide(&mut self, value: &str) {
        if value.len() >= MIN_HIDDEN && !self.hidden.iter().any(|hidden| hidden == value) {
            self.hidden.push(value.to_owned());
        }
    }

    /// Gives `name` this value for one use, over what the environments say.
    pub fn set(&mut self, name: &str, value: String, kind: VariableKind) {
        let resolved = ResolvedVariable {
            name: name.to_owned(),
            value: Some(value),
            kind,
            origin: String::new(),
            inherited: false,
        };
        match self.variables.iter_mut().find(|v| v.name == name) {
            Some(existing) => *existing = resolved,
            None => self.variables.push(resolved),
        }
    }

    pub fn get(&self, name: &str) -> Option<&ResolvedVariable> {
        self.variables.iter().find(|variable| variable.name == name)
    }

    pub fn variables(&self) -> &[ResolvedVariable] {
        &self.variables
    }

    #[cfg(test)]
    pub fn is_defined(&self, name: &str) -> bool {
        self.get(name)
            .is_some_and(|variable| variable.value.is_some())
    }

    /// Replaces every defined `{{name}}`; undefined references stay as written.
    pub fn substitute(&self, text: &str) -> Substituted {
        let mut out = String::with_capacity(text.len());
        let mut undefined: Vec<String> = Vec::new();
        for segment in segments(text) {
            match segment {
                Segment::Text(literal) => out.push_str(&literal),
                Segment::Variable(name) => {
                    match self
                        .get(&name)
                        .and_then(|variable| variable.value.as_deref())
                    {
                        Some(value) => out.push_str(value),
                        None => {
                            out.push_str("{{");
                            out.push_str(&name);
                            out.push_str("}}");
                            if !undefined.contains(&name) {
                                undefined.push(name);
                            }
                        }
                    }
                }
            }
        }
        Substituted {
            text: out,
            undefined,
        }
    }

    /// Masks the values of secret variables wherever they appear in `text`, including encoded
    /// for a URL, a form or JSON.
    pub fn redact(&self, text: &str) -> String {
        let mut forms: Vec<String> = self
            .variables
            .iter()
            .filter(|variable| variable.kind == VariableKind::Secret)
            .filter_map(|variable| variable.value.as_deref())
            .chain(self.hidden.iter().map(String::as_str))
            .filter(|value| value.len() >= 3)
            .flat_map(written_forms)
            .collect();
        // A secret inside another must not leave the rest of the longer one showing.
        forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
        forms.iter().fold(text.to_owned(), |text, form| {
            text.replace(form.as_str(), REDACTED)
        })
    }
}

/// `value` as it may appear in an address, a form or a JSON string.
fn written_forms(value: &str) -> Vec<String> {
    let form: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect();
    let json = Value::String(value.to_owned()).to_string();
    let mut forms = vec![
        value.to_owned(),
        form.replace('+', "%20"),
        form,
        json[1..json.len() - 1].to_owned(),
    ];
    if let Ok(mut url) = url::Url::parse("http://localhost/") {
        url.set_query(Some(value));
        forms.extend(url.query().map(str::to_owned));
        url.set_path(value);
        forms.push(url.path().trim_start_matches('/').to_owned());
    }
    forms.retain(|form| form.len() >= 3);
    forms.dedup();
    forms
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Substituted {
    pub text: String,
    pub undefined: Vec<String>,
}

/// Values that stay out of the versioned files, keyed by environment id and variable name.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChainedValues {
    #[serde(default)]
    pub values: HashMap<String, HashMap<String, String>>,
}

impl ChainedValues {
    pub fn get(&self, environment_id: &str, name: &str) -> Option<&String> {
        self.values.get(environment_id)?.get(name)
    }

    pub fn set(&mut self, environment_id: &str, name: &str, value: String) {
        self.values
            .entry(environment_id.to_owned())
            .or_default()
            .insert(name.to_owned(), value);
    }

    /// Whether there was a value to forget.
    pub fn remove(&mut self, environment_id: &str, name: &str) -> bool {
        self.values
            .get_mut(environment_id)
            .is_some_and(|values| values.remove(name).is_some())
    }
}

/// Chained variables of `environments` fed by `request_key`, with the value found in `body`.
pub fn capture_chained(
    environments: &[&Environment],
    request_key: &str,
    body: &Value,
) -> Vec<(String, String)> {
    let mut captured = Vec::new();
    for environment in environments {
        for variable in &environment.variables {
            let Some(source) = &variable.from else {
                continue;
            };
            if source.request != request_key {
                continue;
            }
            if let Some(value) = json_path(body, &source.path) {
                captured.push((variable.name.clone(), value_to_text(&value)));
            }
        }
    }
    captured
}

/// Evaluates `$`, `$.key`, `$.a.b`, `$.list[0].id` and `$['key with space']`.
pub fn json_path(root: &Value, path: &str) -> Option<Value> {
    let path = path.trim();
    let mut rest = path.strip_prefix('$').unwrap_or(path);
    let mut current = root;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('.') {
            let end = after.find(['.', '[']).unwrap_or(after.len());
            let key = &after[..end];
            if key.is_empty() {
                return None;
            }
            current = current.get(key)?;
            rest = &after[end..];
        } else if let Some(after) = rest.strip_prefix('[') {
            let end = after.find(']')?;
            let inner = after[..end].trim();
            current = if let Some(quoted) = inner
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .or_else(|| inner.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
            {
                current.get(quoted)?
            } else {
                current.get(inner.parse::<usize>().ok()?)?
            };
            rest = &after[end + 1..];
        } else {
            let end = rest.find(['.', '[']).unwrap_or(rest.len());
            current = current.get(&rest[..end])?;
            rest = &rest[end..];
        }
    }
    Some(current.clone())
}

/// Strings without quotes; everything else as compact JSON.
pub fn value_to_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            value.to_string()
        }
    }
}

#[cfg(test)]
#[path = "variables_tests.rs"]
mod tests;
