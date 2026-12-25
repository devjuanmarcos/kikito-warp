use serde_json::json;

use super::*;
use crate::openapi::parse;
use crate::postman::{merge, take_secrets};
use crate::storage::default_collection;

const V5: &str = r#"
type: collection.insomnia.rest/5.0
schema_version: "5.1"
name: Loja
meta: { id: wrk_1 }
collection:
  - name: Clientes
    meta: { id: fld_1, sortKey: -10 }
    authentication: { type: bearer, token: "{{ _.auth.token }}" }
    headers:
      - { name: X-Loja, value: "1" }
    environment: { pagina: 1 }
    children:
      - url: "{{ _.base_url }}/clientes"
        name: Criar cliente
        meta: { id: req_2, sortKey: 2 }
        method: POST
        body:
          mimeType: application/json
          text: |-
            {"nome": "{{ _['nome padrão'] }}"}
        headers:
          - { name: Content-Type, value: application/json }
        scripts: { afterResponse: "console.log(1)" }
      - url: "{{ _.base_url }}/clientes/:id"
        name: Buscar cliente
        meta: { id: req_1, sortKey: 1 }
        method: GET
        parameters:
          - { name: pagina, value: "{{ pagina }}" }
          - { name: busca, value: ana, disabled: true }
          - { name: "", value: "" }
        pathParameters:
          - { name: id, value: "7" }
        authentication: { type: none }
  - name: Entrar
    url: "{{ _.base_url }}/login"
    meta: { id: req_3, sortKey: -20 }
    method: POST
    body:
      mimeType: application/x-www-form-urlencoded
      params:
        - { name: usuario, value: ana }
        - { name: lembrar, value: "1", disabled: true }
  - name: Avisos
    url: ws://localhost/avisos
    meta: { id: ws-req_1 }
  - name: Pedidos gRPC
    url: grpc://localhost
    protoMethodName: /a/b
    meta: { id: greq_1 }
environments:
  name: Base Environment
  data:
    host: http://localhost:5000
    base_url: "{{ _.host }}/api"
    auth: { token: abc-literal }
    nome padrão: Ana
  subEnvironments:
    - name: Homologação
      data: { host: "https://hom.exemplo.com" }
    - name: Meu
      meta: { isPrivate: true }
      data: { host: "http://10.0.0.9" }
"#;

fn value<'a>(variables: &'a [Variable], name: &str) -> &'a Variable {
    variables
        .iter()
        .find(|variable| variable.name == name)
        .unwrap_or_else(|| panic!("sem {name}"))
}

#[test]
fn v5_brings_folders_requests_and_environments() {
    let imported = import(&parse(V5).unwrap()).unwrap();
    assert_eq!(imported.name, "Loja");
    let found: Vec<(String, &str, &str)> = imported
        .requests
        .iter()
        .map(|(path, request)| {
            let url = request.url.as_str();
            (path.join("/"), request.name.as_str(), url)
        })
        .collect();
    assert_eq!(
        found,
        [
            (String::new(), "Entrar", "{{base_url}}/login"),
            (
                "Clientes".into(),
                "Buscar cliente",
                "{{base_url}}/clientes/{{id}}"
            ),
            ("Clientes".into(), "Criar cliente", "{{base_url}}/clientes"),
        ]
    );
    let [login, find, create] = [0, 1, 2].map(|index| &imported.requests[index].1);
    assert_eq!(login.body.kind, BodyKind::Form);
    assert_eq!(login.body.content, "usuario=ana\n# lembrar=1");
    assert_eq!(login.auth, RequestAuth::None);

    assert_eq!(find.auth, RequestAuth::None);
    assert_eq!(find.headers, [KeyValue::new("X-Loja", "1")]);
    assert_eq!(find.params.len(), 2);
    assert_eq!(find.params[0].value, "{{pagina}}");
    assert!(!find.params[1].enabled);

    assert_eq!(create.method, HttpMethod::Post);
    assert_eq!(create.body.kind, BodyKind::Json);
    assert_eq!(create.body.content, r#"{"nome": "{{nome-padrão}}"}"#);
    assert_eq!(
        create.auth,
        RequestAuth::Bearer {
            token: "{{auth.token}}".to_owned()
        }
    );

    let base = &imported.variables;
    assert_eq!(value(base, "base_url").value, "http://localhost:5000/api");
    assert_eq!(value(base, "nome-padrão").value, "Ana");
    assert_eq!(value(base, "pagina").value, "1");
    assert!(value(base, "auth.token").secret);
    assert_eq!(
        imported.skipped_summary().unwrap(),
        "requisições WebSocket (1), requisições gRPC (1), scripts (1), valores dos parâmetros \
         de caminho (1)"
    );
}

#[test]
fn a_replaced_variable_changes_the_ones_made_of_it() {
    let imported = import(&parse(V5).unwrap()).unwrap();
    let [staging, private] = imported.environments.as_slice() else {
        panic!("{:?}", imported.environments);
    };
    assert_eq!(staging.name, "Homologação");
    assert_eq!(
        value(&staging.variables, "base_url").value,
        "https://hom.exemplo.com/api"
    );
    assert_eq!(staging.variables.len(), 2);
    assert!(private.variables.iter().all(|variable| variable.secret));
}

#[test]
fn secrets_of_every_environment_leave_the_files() {
    let collection = default_collection("loja");
    let mut imported = import(&parse(V5).unwrap()).unwrap();
    let secrets = take_secrets(&mut imported, &collection);
    let found: Vec<(&str, &str, &str)> = secrets
        .iter()
        .map(|secret| {
            (
                secret.environment.as_str(),
                secret.name.as_str(),
                secret.value.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            ("base", "auth.token", "abc-literal"),
            ("meu", "host", "http://10.0.0.9"),
            ("meu", "base_url", "http://10.0.0.9/api"),
        ]
    );
    let merged = merge(&collection, imported);
    let written = format!("{merged:?}");
    assert!(!written.contains("abc-literal") && !written.contains("10.0.0.9"));
    assert!(
        merged
            .environment("meu")
            .unwrap()
            .variable("host")
            .unwrap()
            .secret
    );
    assert_eq!(merged.environments.len(), 4);
}

fn v4() -> Value {
    json!({
        "_type": "export",
        "__export_format": 4,
        "resources": [
            { "_id": "req_1", "_type": "request", "parentId": "fld_2", "name": "Listar",
              "method": "GET", "url": "localhost:3000/pedidos", "metaSortKey": 5,
              "authentication": { "type": "apikey", "key": "X-Api-Key", "value": "{{ _.chave | trim }}",
                                  "addTo": "header" } },
            { "_id": "req_2", "_type": "request", "parentId": "fld_1", "name": "Enviar",
              "method": "PURGE", "url": "{{ url }}/enviar", "metaSortKey": 1,
              "body": { "mimeType": "multipart/form-data", "params": [] },
              "authentication": { "type": "oauth2" },
              "headers": [{ "name": "Authorization",
                            "value": "Bearer {% response 'body', 'req_9', 'x' %}" }] },
            { "_id": "fld_2", "_type": "request_group", "parentId": "fld_1", "name": "Interna" },
            { "_id": "fld_1", "_type": "request_group", "parentId": "wrk_1", "name": "Pedidos" },
            { "_id": "wrk_1", "_type": "workspace", "parentId": null, "name": "Loja v4" },
            { "_id": "env_1", "_type": "environment", "parentId": "wrk_1", "name": "Base Environment",
              "data": { "url": "http://localhost:3000", "chave": "", "limite": 10 } },
            { "_id": "env_2", "_type": "environment", "parentId": "env_1", "name": "Produção",
              "data": { "url": "https://api.exemplo.com" } },
            { "_id": "jar_1", "_type": "cookie_jar", "parentId": "wrk_1", "name": "Jar" },
        ],
    })
}

#[test]
fn v4_rebuilds_the_tree() {
    let imported = import(&v4()).unwrap();
    assert_eq!(imported.name, "Loja v4");
    let [(first, list), (second, send)] = imported.requests.as_slice() else {
        panic!("{:?}", imported.requests);
    };
    assert_eq!(first.join("/"), "Pedidos/Interna");
    assert_eq!(list.url, "http://localhost:3000/pedidos");
    assert_eq!(list.headers, [KeyValue::new("X-Api-Key", "{{chave}}")]);
    assert_eq!(second.join("/"), "Pedidos");
    assert_eq!(send.headers[0].value, "Bearer {{insomnia-response}}");
    assert_eq!(value(&imported.variables, "limite").value, "10");
    assert_eq!(imported.environments.len(), 1);
    assert_eq!(imported.environments[0].name, "Produção");
    assert_eq!(
        value(&imported.environments[0].variables, "url").value,
        "https://api.exemplo.com"
    );
    let skipped: Vec<&str> = imported.skipped.keys().map(String::as_str).collect();
    assert_eq!(
        skipped,
        [
            "autenticação oauth2",
            "corpo multipart",
            "filtro trim",
            "método PURGE",
            "tag {% response %}",
        ]
    );
}

#[test]
fn several_workspaces_keep_apart() {
    let imported = import(&json!({
        "_type": "export",
        "__export_format": 4,
        "resources": [
            { "_id": "wrk_1", "_type": "workspace", "name": "Loja" },
            { "_id": "wrk_2", "_type": "workspace", "name": "Estoque" },
            { "_id": "a", "_type": "request", "parentId": "wrk_1", "name": "A", "method": "GET", "url": "/a" },
            { "_id": "b", "_type": "request", "parentId": "wrk_2", "name": "B", "method": "GET", "url": "/b" },
        ],
    }))
    .unwrap();
    let folders: Vec<&[String]> = imported
        .requests
        .iter()
        .map(|(path, _)| path.as_slice())
        .collect();
    assert_eq!(folders, [["Loja"], ["Estoque"]]);
    assert_eq!(imported.requests[0].1.url, "{{baseUrl}}/a");
}

#[test]
fn a_circle_of_variables_ends() {
    let imported = import(&json!({
        "type": "environment.insomnia.rest/5.0",
        "name": "Só ambientes",
        "environments": { "name": "Base", "data": { "a": "{{ _.b }}{{ _.b }}", "b": "{{ _.a }}{{ _.a }}" } },
    }))
    .unwrap();
    assert!(imported.requests.is_empty());
    assert_eq!(imported.variables.len(), 2);
}

#[test]
fn old_exports_and_other_documents_are_refused() {
    let old = json!({ "_type": "export", "__export_format": 3, "resources": [] });
    assert!(import(&old).unwrap_err().to_string().contains("v3"));
    assert!(import(&json!({ "resources": [] })).is_err());
}
