use super::*;
use crate::http::prepare;
use crate::model::VariableKind;
use crate::variables::Scope;

fn response(body: Value) -> ApiResponse {
    ApiResponse {
        status: 200,
        reason: "OK".to_owned(),
        http_version: "HTTP/1.1".to_owned(),
        headers: Vec::new(),
        body: body.to_string().into_bytes(),
        truncated: false,
        elapsed_ms: 1,
        final_url: "http://localhost/graphql".to_owned(),
        redirects: Vec::new(),
    }
}

fn request(query: &str, variables: &str) -> ApiRequest {
    ApiRequest {
        name: "Pedidos".to_owned(),
        method: HttpMethod::Post,
        url: "http://localhost/graphql".to_owned(),
        body: RequestBody {
            kind: BodyKind::Graphql,
            content: query.to_owned(),
            variables: variables.to_owned(),
        },
        ..Default::default()
    }
}

#[test]
fn query_and_variables_go_as_json() {
    let mut scope = Scope::default();
    scope.set("cliente", "7".to_owned(), VariableKind::Manual);
    let query = "query P($id: ID!) {\n  pedidos(cliente: $id) { id }\n}";
    let prepared = prepare(&request(query, r#"{"id": "{{cliente}}"}"#), &scope).unwrap();
    assert_eq!(prepared.header("content-type"), Some("application/json"));
    let sent: Value = serde_json::from_str(prepared.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent, json!({ "query": query, "variables": { "id": "7" } }));

    let prepared = prepare(&request("{ a }", " "), &scope).unwrap();
    let sent: Value = serde_json::from_str(prepared.body.as_deref().unwrap()).unwrap();
    assert_eq!(sent["variables"], json!({}));
}

#[test]
fn a_body_the_server_would_not_read_is_explained() {
    for (query, variables, reason) in [
        ("  ", "", "consulta"),
        ("{ a }", "{\"id\": }", "JSON válido"),
        ("{ a }", "[1]", "objeto JSON"),
    ] {
        let error = prepare(&request(query, variables), &Scope::default()).unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn the_schema_is_asked_with_the_same_login() {
    let mut original = request("{ a }", "{\"x\": 1}");
    original.auth = crate::model::RequestAuth::Bearer {
        token: "abc".to_owned(),
    };
    let asked = schema_request(&original);
    assert_eq!((&asked.auth, &asked.url), (&original.auth, &original.url));
    let prepared = prepare(&asked, &Scope::default()).unwrap();
    assert!(prepared.undefined.is_empty());
    assert!(prepared.body.unwrap().contains("__schema"));
}

#[test]
fn a_schema_is_written_with_the_operations_first() {
    let named = |name: &str| json!({ "kind": "OBJECT", "name": name, "ofType": null });
    let required = |of: Value| json!({ "kind": "NON_NULL", "name": null, "ofType": of });
    let schema = json!({ "data": { "__schema": {
        "queryType": { "name": "Query" },
        "mutationType": null,
        "subscriptionType": null,
        "types": [
            { "kind": "OBJECT", "name": "__Type", "fields": [] },
            { "kind": "SCALAR", "name": "ID", "fields": null },
            { "kind": "SCALAR", "name": "Data", "fields": null },
            { "kind": "OBJECT", "name": "Pedido", "description": "Uma compra.",
              "interfaces": [{ "kind": "INTERFACE", "name": "No", "ofType": null }],
              "fields": [
                { "name": "id", "args": [], "type": required(named("ID")) },
                { "name": "total", "args": null, "type": named("Float"), "isDeprecated": true },
            ] },
            { "kind": "OBJECT", "name": "Query", "interfaces": [], "fields": [{
                "name": "pedidos",
                "description": null,
                "args": [{ "name": "primeiros", "type": named("Int"), "defaultValue": "10" }],
                "type": required(json!({
                    "kind": "LIST", "name": null, "ofType": required(named("Pedido"))
                })),
            }] },
            { "kind": "ENUM", "name": "Estado", "enumValues": [
                { "name": "ABERTO", "isDeprecated": false },
                { "name": "VELHO", "isDeprecated": true },
            ] },
            { "kind": "INPUT_OBJECT", "name": "Filtro", "inputFields": [
                { "name": "estado", "type": named("Estado"), "defaultValue": null },
            ] },
            { "kind": "UNION", "name": "Achado", "possibleTypes": [named("A"), named("B")] },
        ],
    } } });
    let schema = read_schema(&response(schema)).unwrap();
    assert_eq!(schema.types, 6);
    assert_eq!(
        schema.text,
        "type Query {
  pedidos(primeiros: Int = 10): [Pedido!]!
}

union Achado = A | B

scalar Data

enum Estado {
  ABERTO
  VELHO @deprecated
}

input Filtro {
  estado: Estado
}

# Uma compra.
type Pedido implements No {
  id: ID!
  total: Float @deprecated
}"
    );
}

#[test]
fn a_refusal_keeps_what_the_server_said() {
    let refusal = json!({ "errors": [{ "message": "introspection is off" }] });
    let error = read_schema(&response(refusal)).unwrap_err();
    assert!(error.contains("introspection is off"), "{error}");
    let mut page = response(json!(null));
    page.body = b"<html>".to_vec();
    assert!(read_schema(&page).unwrap_err().contains("não é JSON"));
}
