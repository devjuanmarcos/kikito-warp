use serde_json::json;

use super::*;
use crate::model::{ChainedSource, Variable};

struct Values;

impl ValueSource for Values {
    fn secret(&self, environment_id: &str, name: &str) -> Option<String> {
        (environment_id == "base" && name == "apiKey").then(|| "chave-secreta".to_owned())
    }

    fn chained(&self, name: &str) -> Option<String> {
        (name == "token").then(|| "eyJhbGciOi".to_owned())
    }
}

fn manual(name: &str, value: &str) -> Variable {
    Variable {
        name: name.to_owned(),
        value: value.to_owned(),
        ..Default::default()
    }
}

fn environments() -> (Environment, Environment) {
    let mut base = Environment::new("base", "Base");
    base.variables = vec![
        manual("baseUrl", "http://base"),
        manual("userEmail", "base@exemplo.dev"),
        Variable {
            name: "apiKey".to_owned(),
            secret: true,
            ..Default::default()
        },
        Variable {
            name: "password".to_owned(),
            secret: true,
            ..Default::default()
        },
    ];
    let mut local = Environment::new("local", "Local");
    local.variables = vec![
        manual("baseUrl", "http://localhost:4000"),
        Variable {
            name: "token".to_owned(),
            from: Some(ChainedSource {
                request: "auth/login".to_owned(),
                path: "$.token".to_owned(),
            }),
            ..Default::default()
        },
    ];
    (base, local)
}

#[test]
fn segments_split_variables_and_literals() {
    assert_eq!(
        segments("{{baseUrl}}/v1/orders/{{ orderId }}"),
        vec![
            Segment::Variable("baseUrl".to_owned()),
            Segment::Text("/v1/orders/".to_owned()),
            Segment::Variable("orderId".to_owned()),
        ]
    );
}

#[test]
fn segments_keep_invalid_or_unclosed_braces_literal() {
    assert_eq!(
        segments("a {{ não é }} b {{x"),
        vec![Segment::Text("a {{ não é }} b {{x".to_owned())]
    );
    assert_eq!(segments(""), Vec::<Segment>::new());
}

#[test]
fn referenced_names_are_distinct_and_ordered() {
    assert_eq!(
        referenced_names("{{b}} {{a}} {{b}}"),
        vec!["b".to_owned(), "a".to_owned()]
    );
}

#[test]
fn active_environment_overrides_base() {
    let (base, local) = environments();
    let scope = Scope::build(Some(&base), Some(&local), &Values);
    let base_url = scope.get("baseUrl").unwrap();
    assert_eq!(base_url.value.as_deref(), Some("http://localhost:4000"));
    assert_eq!(base_url.origin, "Local");
    assert!(!base_url.inherited);
    let email = scope.get("userEmail").unwrap();
    assert!(email.inherited);
    assert_eq!(email.origin, "Base");
}

#[test]
fn substitution_reports_undefined_names() {
    let (base, local) = environments();
    let scope = Scope::build(Some(&base), Some(&local), &Values);
    let result = scope.substitute("{{baseUrl}}/v1/orders/{{orderId}}?k={{password}}");
    assert_eq!(
        result.text,
        "http://localhost:4000/v1/orders/{{orderId}}?k={{password}}"
    );
    assert_eq!(
        result.undefined,
        vec!["orderId".to_owned(), "password".to_owned()]
    );
}

#[test]
fn secrets_and_chained_values_come_from_the_value_source() {
    let (base, local) = environments();
    let scope = Scope::build(Some(&base), Some(&local), &Values);
    assert!(scope.is_defined("apiKey"));
    assert!(!scope.is_defined("password"));
    assert_eq!(
        scope.substitute("Bearer {{token}}").text,
        "Bearer eyJhbGciOi"
    );
}

#[test]
fn redact_masks_secret_values() {
    let (base, local) = environments();
    let scope = Scope::build(Some(&base), Some(&local), &Values);
    assert_eq!(
        scope.redact("x-api-key: chave-secreta"),
        format!("x-api-key: {REDACTED}")
    );
}

struct OddSecrets;

impl ValueSource for OddSecrets {
    fn secret(&self, _: &str, name: &str) -> Option<String> {
        match name {
            "apiKey" => Some("a b/c+\"ç\"&d".to_owned()),
            "password" => Some("a b/c+\"ç\"&d-longa".to_owned()),
            _ => None,
        }
    }

    fn chained(&self, _: &str) -> Option<String> {
        None
    }
}

#[test]
fn redact_masks_encoded_secrets() {
    let (base, _) = environments();
    let scope = Scope::build(Some(&base), None, &OddSecrets);
    let mut url = url::Url::parse("http://localhost/?k=a b/c+\"ç\"&d").unwrap();
    assert_eq!(
        scope.redact(url.as_str()),
        format!("http://localhost/?k={REDACTED}")
    );
    url.set_query(None);
    url.query_pairs_mut().append_pair("k", "a b/c+\"ç\"&d");
    assert_eq!(
        scope.redact(url.as_str()),
        format!("http://localhost/?k={REDACTED}")
    );
    let body = json!({ "k": "a b/c+\"ç\"&d" }).to_string();
    assert_eq!(scope.redact(&body), format!("{{\"k\":\"{REDACTED}\"}}"));
    assert_eq!(scope.redact("a b/c+\"ç\"&d-longa"), REDACTED);
}

#[test]
fn base_alone_is_not_marked_inherited() {
    let (base, _) = environments();
    let scope = Scope::build(Some(&base), Some(&base), &Values);
    assert!(!scope.get("baseUrl").unwrap().inherited);
}

#[test]
fn json_path_reads_nested_values() {
    let body = json!({
        "token": "abc",
        "data": [{ "id": "ord_1" }, { "id": "ord_2" }],
        "with space": { "n": 3 }
    });
    assert_eq!(json_path(&body, "$.token"), Some(json!("abc")));
    assert_eq!(json_path(&body, "$.data[1].id"), Some(json!("ord_2")));
    assert_eq!(json_path(&body, "$['with space'].n"), Some(json!(3)));
    assert_eq!(json_path(&body, "data[0].id"), Some(json!("ord_1")));
    assert_eq!(json_path(&body, "$"), Some(body.clone()));
    assert_eq!(json_path(&body, "$.missing"), None);
    assert_eq!(json_path(&body, "$.data[9]"), None);
}

#[test]
fn capture_chained_extracts_values_for_the_source_request() {
    let (base, local) = environments();
    let captured = capture_chained(
        &[&base, &local],
        "auth/login",
        &json!({ "token": "novo-token" }),
    );
    assert_eq!(
        captured,
        vec![("token".to_owned(), "novo-token".to_owned())]
    );
    assert!(capture_chained(&[&base, &local], "outra", &json!({ "token": "x" })).is_empty());
}

#[test]
fn chained_values_are_kept_per_environment() {
    let mut values = ChainedValues::default();
    values.set("local", "token", "a".to_owned());
    values.set("staging", "token", "b".to_owned());
    assert_eq!(values.get("local", "token").map(String::as_str), Some("a"));
    assert_eq!(
        values.get("staging", "token").map(String::as_str),
        Some("b")
    );
    assert_eq!(values.get("base", "token"), None);
}

#[test]
fn value_to_text_unquotes_strings_only() {
    assert_eq!(value_to_text(&json!("x")), "x");
    assert_eq!(value_to_text(&json!(42)), "42");
    assert_eq!(value_to_text(&json!({"a": 1})), "{\"a\":1}");
}
