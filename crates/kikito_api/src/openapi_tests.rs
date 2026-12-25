use super::*;

const PETS: &str = r##"
openapi: 3.0.1
info: { title: Loja, version: "1" }
servers:
  - url: https://{region}.loja.com/v1/
    description: Produção
    variables: { region: { default: br } }
  - url: http://localhost:5000
security:
  - bearer: []
paths:
  /pets/{petId}:
    parameters:
      - { name: petId, in: path, required: true, schema: { type: integer } }
      - { name: lang, in: query, schema: { type: string, default: pt } }
    get:
      tags: [Pets]
      summary: Buscar pet
      parameters:
        - { name: lang, in: query, required: true, example: en }
        - { name: X-Trace, in: header, schema: { type: string } }
      responses:
        200: { description: ok }
    put:
      tags: [Pets]
      operationId: trocarPet
      requestBody: { $ref: "#/components/requestBodies/Pet" }
      responses: { 204: { description: ok } }
  /login:
    post:
      security: []
      requestBody:
        content:
          application/x-www-form-urlencoded:
            schema:
              type: object
              properties: { user: { type: string }, password: { type: string } }
  /v1/fotos:
    post:
      requestBody:
        content: { multipart/form-data: { schema: { type: object } } }
components:
  securitySchemes:
    bearer: { type: http, scheme: bearer }
  requestBodies:
    Pet:
      content:
        application/json:
          schema: { $ref: "#/components/schemas/Pet" }
  schemas:
    Pet:
      type: object
      properties:
        id: { type: integer, readOnly: true }
        name: { type: string, example: Rex }
        kind: { type: string, enum: [dog, cat] }
        parent: { $ref: "#/components/schemas/Pet" }
        born: { type: string, format: date }
"##;

fn request<'a>(document: &'a Document, name: &str) -> (&'a [String], &'a ApiRequest) {
    let (folder, request) = document
        .imported
        .requests
        .iter()
        .find(|(_, request)| request.name == name)
        .unwrap_or_else(|| panic!("sem {name}: {:?}", document.imported.requests));
    (folder, request)
}

#[test]
fn reads_an_openapi_document_in_yaml() {
    let document = import(&parse(PETS).unwrap()).unwrap();
    assert_eq!(document.imported.name, "Loja");
    assert_eq!(
        document.servers,
        [
            ("Produção".to_owned(), "https://br.loja.com/v1".to_owned()),
            (String::new(), "http://localhost:5000".to_owned()),
        ]
    );
    let (folder, get) = request(&document, "Buscar pet");
    assert_eq!(folder, ["Pets"]);
    assert_eq!(get.url, "{{baseUrl}}/pets/{{petId}}");
    assert_eq!(
        get.params,
        [KeyValue {
            name: "lang".into(),
            value: "en".into(),
            enabled: true
        }]
    );
    assert_eq!(get.headers[0].name, "X-Trace");
    assert!(!get.headers[0].enabled);
    assert_eq!(
        get.auth,
        RequestAuth::Bearer {
            token: "{{token}}".into()
        }
    );

    let (_, put) = request(&document, "trocarPet");
    let body: Value = serde_json::from_str(&put.body.content).unwrap();
    assert_eq!(body["name"], "Rex");
    assert_eq!(body["kind"], "dog");
    assert_eq!(body["born"], "2026-01-31");
    assert_eq!(body["parent"]["name"], "Rex");
    assert!(body.get("id").is_none());

    let (folder, login) = request(&document, "POST /login");
    assert_eq!(folder, ["login"]);
    assert!(login.auth.is_none());
    assert_eq!(login.body.kind, BodyKind::Form);
    assert!(login.body.content.contains("password=string"));

    let (folder, _) = request(&document, "POST /v1/fotos");
    assert_eq!(folder, ["fotos"]);
    assert_eq!(document.imported.skipped["corpo multipart/form-data"], 1);
    assert!(document.imported.variables[0].secret);
}

#[test]
fn reads_a_swagger_2_document() {
    let document = json!({
        "swagger": "2.0",
        "info": { "title": "Antiga" },
        "host": "api.antiga.com",
        "basePath": "/v2/",
        "schemes": ["http"],
        "securityDefinitions": { "key": { "type": "apiKey", "in": "header", "name": "X-Api-Key" } },
        "paths": {
            "/itens": {
                "post": {
                    "security": [{ "key": [] }],
                    "parameters": [{ "in": "body", "name": "item", "schema": { "$ref": "#/definitions/Item" } }],
                },
            },
        },
        "definitions": { "Item": { "properties": { "qtd": { "type": "integer" } } } },
    });
    let document = import(&document).unwrap();
    assert_eq!(document.servers[0].1, "http://api.antiga.com/v2");
    let (_, item) = request(&document, "POST /itens");
    assert_eq!(item.body.content, "{\n  \"qtd\": 0\n}");
    assert_eq!(item.headers[0].value, "{{apiKey}}");
}

#[test]
fn other_documents_are_refused() {
    assert!(import(&json!({ "info": {} })).is_err());
    assert!(import(&json!({ "openapi": "3.0.0" })).is_err());
    assert!(parse("{ não").is_err());
}
