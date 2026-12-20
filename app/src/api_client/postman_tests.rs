use super::*;
use crate::api_client::storage::default_collection;

const SAMPLE: &str = r#"{
  "info": { "name": "fixture API", "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json" },
  "item": [
    {
      "name": "Auth",
      "item": [
        {
          "name": "Login",
          "request": {
            "method": "POST",
            "header": [{ "key": "Content-Type", "value": "application/json" }],
            "url": { "raw": "{{baseUrl}}/auth/login" },
            "body": { "mode": "raw", "raw": "{\"email\": \"{{userEmail}}\"}", "options": { "raw": { "language": "json" } } }
          }
        }
      ]
    },
    {
      "name": "Pedidos",
      "item": [
        {
          "name": "Listar pedidos",
          "request": {
            "method": "GET",
            "header": [{ "key": "X-Debug", "value": "1", "disabled": true }],
            "url": {
              "raw": "{{baseUrl}}/v1/orders?page=1",
              "query": [{ "key": "page", "value": "1" }]
            },
            "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "{{token}}" }] }
          }
        }
      ]
    },
    { "name": "Saúde", "request": "{{baseUrl}}/health" }
  ],
  "variable": [{ "key": "baseUrl", "value": "http://localhost:4000" }, { "key": "userEmail", "value": "dev@fixture.local" }]
}"#;

#[test]
fn import_reads_folders_requests_and_variables() {
    let imported = import(SAMPLE).unwrap();
    assert_eq!(imported.name, "fixture API");
    assert_eq!(imported.requests.len(), 3);
    let (folders, login) = &imported.requests[0];
    assert_eq!(folders, &vec!["Auth".to_owned()]);
    assert_eq!(login.method, HttpMethod::Post);
    assert_eq!(login.body.kind, BodyKind::Json);
    let (_, list) = &imported.requests[1];
    assert_eq!(list.url, "{{baseUrl}}/v1/orders");
    assert_eq!(list.params, vec![KeyValue::new("page", "1")]);
    assert!(!list.headers[0].enabled);
    assert_eq!(
        list.auth,
        RequestAuth::Bearer {
            token: "{{token}}".to_owned()
        }
    );
    let (root, health) = &imported.requests[2];
    assert!(root.is_empty());
    assert_eq!(health.url, "{{baseUrl}}/health");
    assert_eq!(imported.variables.len(), 2);
}

#[test]
fn import_rejects_other_documents() {
    assert!(import("[]").is_err());
    assert!(import("not json").is_err());
}

#[test]
fn merge_adds_folders_without_overwriting() {
    let collection = default_collection("fixture");
    let once = merge(&collection, import(SAMPLE).unwrap());
    let twice = merge(&once, import(SAMPLE).unwrap());
    assert_eq!(once.request_count(), 3);
    assert_eq!(twice.request_count(), 6);
    assert!(twice.request(&RequestRef::new("auth", "login-2")).is_some());
    let pedidos = twice
        .folders
        .iter()
        .find(|folder| folder.path == "pedidos")
        .unwrap();
    assert_eq!(pedidos.name, "Pedidos");
    let base = twice.base_environment().unwrap();
    // `baseUrl` already existed in the default Base environment and is kept.
    assert_eq!(
        base.variable("baseUrl").unwrap().value,
        "http://localhost:3000"
    );
    assert_eq!(
        base.variable("userEmail").unwrap().value,
        "dev@fixture.local"
    );
}

#[test]
fn export_round_trips_through_import() {
    let collection = merge(&default_collection("fixture"), import(SAMPLE).unwrap());
    let exported = export(&collection);
    let reimported = import(&exported).unwrap();
    assert_eq!(reimported.name, "fixture API");
    assert_eq!(reimported.requests.len(), 3);
    let list = reimported
        .requests
        .iter()
        .map(|(_, request)| request)
        .find(|request| request.name == "Listar pedidos")
        .unwrap();
    assert_eq!(list.url, "{{baseUrl}}/v1/orders");
    assert_eq!(list.params, vec![KeyValue::new("page", "1")]);
    assert!(matches!(list.auth, RequestAuth::Bearer { .. }));
}

#[test]
fn export_skips_secret_variables() {
    let mut collection = default_collection("fixture");
    collection.environments[0].variables.push(Variable {
        name: "apiKey".to_owned(),
        secret: true,
        ..Default::default()
    });
    assert!(!export(&collection).contains("apiKey"));
}
