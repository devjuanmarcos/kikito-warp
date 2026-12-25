use super::*;
use crate::storage::{self, default_collection};

#[test]
fn the_content_tells_the_format() {
    let source = |text: &str| read(text).unwrap().source;
    assert_eq!(source("openapi: 3.0.0\npaths: {}"), Source::OpenApi);
    assert_eq!(source(r#"{"swagger":"2.0","paths":{}}"#), Source::OpenApi);
    assert_eq!(
        source("\u{feff}{\"info\":{\"name\":\"a\"},\"item\":[]}"),
        Source::Postman
    );
    assert_eq!(
        source(r#"{"_type":"export","__export_format":4,"resources":[]}"#),
        Source::Insomnia
    );
    assert_eq!(
        source("type: collection.insomnia.rest/5.0\nname: Loja\ncollection: []"),
        Source::Insomnia
    );
}

#[test]
fn anything_else_says_what_is_accepted() {
    for text in ["{\"a\":1}", "[]", "texto solto"] {
        let error = read(text).err().unwrap().to_string();
        assert!(error.contains("Insomnia"), "{error}");
    }
}

const API: &str = r#"
openapi: 3.0.0
info: { title: Loja }
servers:
  - { url: "https://api.exemplo.com", description: Produção }
  - { url: "http://localhost:5000", description: Local }
paths:
  /clientes: { get: { summary: Listar, tags: [Clientes] } }
"#;

const INSOMNIA: &str = r#"
type: collection.insomnia.rest/5.0
name: Loja
collection:
  - { name: Listar, method: GET, url: "{{ _.host }}/clientes", authentication: { type: bearer, token: abc-literal } }
environments:
  name: Base
  data: { host: "http://localhost:5000" }
  subEnvironments:
    - { name: Produção, data: { host: "https://api.exemplo.com" } }
"#;

fn address<'a>(collection: &'a Collection, environment: &str) -> Option<&'a str> {
    let environment = collection.environment(environment).unwrap();
    environment.variable(BASE_URL).map(|v| v.value.as_str())
}

#[test]
fn importing_twice_adds_nothing() {
    let known = default_collection("loja");
    let first = read(API).unwrap().add_to(&known, true);
    assert_eq!(first.summary, "1 requisições importadas (OpenAPI)");
    assert_eq!(
        address(&first.collection, "base"),
        Some("https://api.exemplo.com")
    );
    assert_eq!(
        address(&first.collection, "local"),
        Some("http://localhost:5000")
    );

    let again = read(API).unwrap().add_to(&first.collection, false);
    assert_eq!(again.collection, first.collection);
    assert!(
        again.summary.contains("Já existiam: 1"),
        "{}",
        again.summary
    );
}

#[test]
fn an_address_already_set_is_kept() {
    let known = default_collection("loja");
    let added = read(API).unwrap().add_to(&known, false);
    assert_eq!(
        address(&added.collection, "base"),
        Some("http://localhost:3000")
    );
}

#[test]
fn an_insomnia_export_reaches_the_files_without_its_secrets() {
    let project = tempfile::tempdir().unwrap();
    let known = default_collection("loja");
    let added = read(INSOMNIA).unwrap().add_to(&known, true);
    assert_eq!(added.secrets.len(), 1);
    storage::save_additions(project.path(), &known, &added.collection).unwrap();

    let saved = storage::load_collection_or_first(project.path(), "loja", None).unwrap();
    assert_eq!(saved.requests().count(), 1);
    assert_eq!(address(&saved, "base"), None);
    let production = saved.environments.iter().find(|env| env.name == "Produção");
    assert_eq!(
        production.unwrap().variable("host").unwrap().value,
        "https://api.exemplo.com"
    );
    assert!(!format!("{saved:?}").contains("abc-literal"));
}
