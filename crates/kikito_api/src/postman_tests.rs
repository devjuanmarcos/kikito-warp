use super::*;
use crate::storage::default_collection;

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

const PROTECTED: &str = r#"{
  "info": { "name": "Loja" },
  "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "literal-abc" }] },
  "event": [{ "listen": "test", "script": { "exec": [""] } }],
  "item": [
    {
      "name": "Environments",
      "item": [
        {
          "name": "Listar",
          "event": [{ "listen": "test", "script": { "exec": ["pm.test()"] } }],
          "request": { "method": "GET", "url": "{{baseUrl}}/a" }
        }
      ]
    },
    {
      "name": "Interna",
      "auth": { "type": "basic", "basic": [
        { "key": "username", "value": "dev" }, { "key": "password", "value": "senha123" }
      ] },
      "item": [
        {
          "name": "Herda",
          "request": { "method": "POST", "url": "{{baseUrl}}/b", "auth": null, "body": { "mode": "formdata", "formdata": [] } }
        },
        {
          "name": "Pública",
          "request": {
            "url": "{{baseUrl}}/c",
            "auth": { "type": "noauth" },
            "header": [
              { "key": "X-Api-Key", "value": "literal-abc" },
              { "key": "Authorization", "value": "Bearer {{token-postman}}" }
            ]
          }
        },
        {
          "name": "OAuth",
          "request": {
            "url": { "raw": "{{baseUrl}}/:id", "variable": [{ "key": "id", "value": "1" }] },
            "auth": { "type": "oauth2" }
          },
          "response": [{ "name": "ok" }]
        }
      ]
    }
  ],
  "variable": [{ "key": "apiKey", "value": "xyz-789", "type": "secret" }]
}"#;

#[test]
fn import_inherits_auth_and_lists_what_it_skips() {
    let imported = import(PROTECTED).unwrap();
    let auth: Vec<&str> = imported
        .requests
        .iter()
        .map(|(_, request)| auth_name(&request.auth))
        .collect();
    assert_eq!(auth, ["bearer", "basic", "none", "none"]);
    assert_eq!(
        imported.skipped_summary().unwrap(),
        "autenticação oauth2 (1), corpo formdata (1), respostas de exemplo (1), scripts (1), \
         variáveis de caminho (1)"
    );
    assert_eq!(import(SAMPLE).unwrap().skipped_summary(), None);
}

fn auth_name(auth: &RequestAuth) -> &'static str {
    match auth {
        RequestAuth::None => "none",
        RequestAuth::Bearer { .. } => "bearer",
        RequestAuth::Basic { .. } => "basic",
        RequestAuth::OAuth2(_) => "oauth2",
    }
}

#[test]
fn literal_credentials_never_reach_the_collection() {
    let collection = default_collection("loja");
    let mut imported = import(PROTECTED).unwrap();
    let secrets = take_secrets(&mut imported, &collection);
    let pair = |name: &str, value: &str| ImportedSecret {
        environment: BASE_ENVIRONMENT_ID.to_owned(),
        name: name.to_owned(),
        value: value.to_owned(),
    };
    // `token-postman` is already used by a request, so it can't be taken.
    assert_eq!(
        secrets,
        [
            pair("token-postman-2", "literal-abc"),
            pair("senha-postman", "senha123"),
            pair("apiKey", "xyz-789"),
        ]
    );
    let merged = merge(&collection, imported);
    let written = format!("{merged:?}");
    for secret in &secrets {
        assert!(!written.contains(secret.value.as_str()));
    }
    assert_eq!(
        merged
            .request(&RequestRef::new("environments-2", "listar"))
            .unwrap()
            .request
            .auth,
        RequestAuth::Bearer {
            token: "{{token-postman-2}}".to_owned()
        }
    );
    let public = merged
        .request(&RequestRef::new("interna", "publica"))
        .unwrap();
    assert_eq!(public.request.headers[0].value, "{{token-postman-2}}");
    assert_eq!(public.request.headers[1].value, "Bearer {{token-postman}}");
    let base = merged.base_environment().unwrap();
    for secret in &secrets {
        assert!(base.variable(&secret.name).unwrap().secret);
    }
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

#[test]
fn a_graphql_body_survives_export_and_import() {
    let mut original = ApiRequest::new("Pedidos");
    original.body = RequestBody {
        kind: BodyKind::Graphql,
        content: "query P($id: ID) { pedidos(id: $id) { id } }".to_owned(),
        variables: "{\"id\": 1}".to_owned(),
    };
    let exported = export_request(&original);
    let body = parse_body(&exported["request"]["body"], &mut Imported::default());
    assert_eq!(body, original.body);
}
