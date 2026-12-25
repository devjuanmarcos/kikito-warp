//! One-line response assertions, the lightweight stand-in for scripted tests.
//!
//! ```text
//! status == 200          status < 300          status 2xx
//! time < 500
//! body contains "ord_"
//! header content-type contains "json"      header x-request-id exists
//! json $.id exists       json $.status == "shipped"      json $.total > 0
//! ```
//! Blank lines and lines starting with `#` or `//` are ignored.

use serde_json::Value;

use super::http::ApiResponse;
use super::variables::json_path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssertionResult {
    pub label: String,
    pub passed: bool,
    /// Expected/received explanation for failures and parse errors.
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Comparison {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Comparison {
    fn parse(token: &str) -> Option<Self> {
        match token {
            "==" | "=" => Some(Comparison::Eq),
            "!=" => Some(Comparison::Ne),
            "<" => Some(Comparison::Lt),
            "<=" => Some(Comparison::Le),
            ">" => Some(Comparison::Gt),
            ">=" => Some(Comparison::Ge),
            _ => None,
        }
    }

    fn holds(self, ordering: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering::{Equal, Greater, Less};
        match self {
            Comparison::Eq => ordering == Equal,
            Comparison::Ne => ordering != Equal,
            Comparison::Lt => ordering == Less,
            Comparison::Le => ordering != Greater,
            Comparison::Gt => ordering == Greater,
            Comparison::Ge => ordering != Less,
        }
    }
}

/// Lines of `script` that are assertions, without comments and blanks.
pub fn assertion_lines(script: &str) -> Vec<&str> {
    script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("//"))
        .collect()
}

pub fn evaluate(script: &str, response: &ApiResponse) -> Vec<AssertionResult> {
    let json = response.json();
    assertion_lines(script)
        .into_iter()
        .map(|line| match evaluate_line(line, response, json.as_ref()) {
            Ok(None) => AssertionResult {
                label: line.to_owned(),
                passed: true,
                detail: None,
            },
            Ok(Some(failure)) => AssertionResult {
                label: line.to_owned(),
                passed: false,
                detail: Some(failure),
            },
            Err(error) => AssertionResult {
                label: line.to_owned(),
                passed: false,
                detail: Some(error),
            },
        })
        .collect()
}

/// Lines of `script` that are not valid assertions, each with the reason.
pub fn syntax_errors(script: &str) -> Vec<(String, String)> {
    let any_response = ApiResponse {
        status: 200,
        reason: String::new(),
        http_version: String::new(),
        headers: Vec::new(),
        body: Vec::new(),
        truncated: false,
        elapsed_ms: 0,
        final_url: String::new(),
        redirects: Vec::new(),
    };
    assertion_lines(script)
        .into_iter()
        .filter_map(|line| {
            let error = evaluate_line(line, &any_response, Some(&Value::Null)).err()?;
            Some((line.to_owned(), error))
        })
        .collect()
}

/// `Ok(None)` when the assertion holds, `Ok(Some(reason))` when it fails, `Err` when it cannot be
/// parsed.
fn evaluate_line(
    line: &str,
    response: &ApiResponse,
    json: Option<&Value>,
) -> Result<Option<String>, String> {
    let (subject, rest) = split_word(line);
    match subject.to_ascii_lowercase().as_str() {
        "status" => {
            let rest = rest.trim();
            if let Some(class) = rest.strip_suffix("xx").or_else(|| rest.strip_suffix("XX"))
                && let Ok(digit) = class.parse::<u16>()
            {
                let passed = response.status / 100 == digit;
                return Ok(
                    (!passed).then(|| format!("esperado {digit}xx, recebido {}", response.status))
                );
            }
            let (comparison, expected) = comparison_and_operand(rest)?;
            let expected: u16 = expected
                .parse()
                .map_err(|_| format!("status precisa ser um número, não «{expected}»"))?;
            let passed = comparison.holds(response.status.cmp(&expected));
            Ok((!passed).then(|| format!("esperado {rest}, recebido {}", response.status)))
        }
        "time" | "tempo" => {
            let (comparison, expected) = comparison_and_operand(rest.trim())?;
            let expected: u64 = expected
                .trim_end_matches("ms")
                .trim()
                .parse()
                .map_err(|_| format!("tempo precisa ser em ms, não «{expected}»"))?;
            let passed = comparison.holds(response.elapsed_ms.cmp(&expected));
            Ok((!passed).then(|| format!("respondeu em {} ms", response.elapsed_ms)))
        }
        "body" | "corpo" => {
            let (verb, operand) = split_word(rest.trim());
            if !verb.eq_ignore_ascii_case("contains") && !verb.eq_ignore_ascii_case("contém") {
                return Err("use: body contains \"texto\"".to_owned());
            }
            let needle = unquote(operand.trim());
            let passed = response.text().contains(needle);
            Ok((!passed).then(|| format!("o corpo não contém «{needle}»")))
        }
        "header" => {
            let (name, rest) = split_word(rest.trim());
            if name.is_empty() {
                return Err("use: header <nome> exists | contains \"texto\"".to_owned());
            }
            let value = response.header(name);
            let (verb, operand) = split_word(rest.trim());
            match verb.to_ascii_lowercase().as_str() {
                "exists" | "existe" => Ok(value.is_none().then(|| format!("sem o header {name}"))),
                "contains" | "contém" => {
                    let needle = unquote(operand.trim());
                    let passed = value.is_some_and(|value| value.contains(needle));
                    Ok((!passed).then(|| match value {
                        Some(value) => format!("{name}: {value}"),
                        None => format!("sem o header {name}"),
                    }))
                }
                _ => Err("use: header <nome> exists | contains \"texto\"".to_owned()),
            }
        }
        "json" => {
            let (path, rest) = split_word(rest.trim());
            let Some(json) = json else {
                return Ok(Some("a resposta não é JSON".to_owned()));
            };
            let found = json_path(json, path);
            let rest = rest.trim();
            if rest.eq_ignore_ascii_case("exists") || rest.eq_ignore_ascii_case("existe") {
                return Ok(found.is_none().then(|| format!("{path} não existe")));
            }
            let (comparison, expected) = comparison_and_operand(rest)?;
            let Some(found) = found else {
                return Ok(Some(format!("{path} não existe")));
            };
            let expected_value: Value = serde_json::from_str(expected)
                .unwrap_or_else(|_| Value::String(unquote(expected).to_owned()));
            let ordering = compare_json(&found, &expected_value);
            let passed = match ordering {
                Some(ordering) => comparison.holds(ordering),
                None => comparison == Comparison::Ne,
            };
            Ok((!passed).then(|| format!("esperado {rest}, recebido {found}")))
        }
        _ => Err("não entendi; comece com status, time, body, header ou json".to_owned()),
    }
}

fn compare_json(found: &Value, expected: &Value) -> Option<std::cmp::Ordering> {
    match (found, expected) {
        (Value::Number(a), Value::Number(b)) => a.as_f64()?.partial_cmp(&b.as_f64()?),
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => (found == expected).then_some(std::cmp::Ordering::Equal),
    }
}

fn split_word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    match text.find(char::is_whitespace) {
        Some(index) => (&text[..index], &text[index..]),
        None => (text, ""),
    }
}

fn comparison_and_operand(text: &str) -> Result<(Comparison, &str), String> {
    let (operator, operand) = split_word(text);
    let comparison =
        Comparison::parse(operator).ok_or_else(|| format!("operador desconhecido «{operator}»"))?;
    let operand = operand.trim();
    if operand.is_empty() {
        return Err("falta o valor esperado".to_owned());
    }
    Ok((comparison, operand))
}

fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| {
            text.strip_prefix('\'')
                .and_then(|inner| inner.strip_suffix('\''))
        })
        .unwrap_or(text)
}

#[cfg(test)]
#[path = "assertions_tests.rs"]
mod tests;
