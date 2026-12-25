use super::*;

#[test]
fn request_round_trips_through_yaml() {
    let request = ApiRequest {
        name: "Criar pedido".to_owned(),
        method: HttpMethod::Post,
        url: "{{baseUrl}}/v1/orders".to_owned(),
        seq: Some(2),
        params: vec![KeyValue::new("page", "1")],
        headers: vec![KeyValue {
            name: "X-Client".to_owned(),
            value: "kikito-terminal".to_owned(),
            enabled: false,
        }],
        auth: RequestAuth::Bearer {
            token: "{{token}}".to_owned(),
        },
        body: RequestBody {
            kind: BodyKind::Json,
            content: "{\n  \"giftWrap\": false\n}".to_owned(),
            ..Default::default()
        },
        tests: "status < 300".to_owned(),
        created_by: Some("Claude".to_owned()),
    };
    let yaml = serde_yaml::to_string(&request).unwrap();
    assert!(yaml.contains("method: POST"));
    assert!(yaml.contains("type: bearer"));
    assert_eq!(serde_yaml::from_str::<ApiRequest>(&yaml).unwrap(), request);
}

#[test]
fn minimal_request_file_uses_defaults() {
    let request: ApiRequest =
        serde_yaml::from_str("name: Login\nurl: http://localhost/\n").unwrap();
    assert_eq!(request.method, HttpMethod::Get);
    assert!(request.auth.is_none());
    assert!(request.body.is_empty());
    assert!(request.headers.is_empty());
}

#[test]
fn defaults_are_not_written() {
    let yaml = serde_yaml::to_string(&ApiRequest::new("Vazia")).unwrap();
    assert!(!yaml.contains("headers"));
    assert!(!yaml.contains("auth"));
    assert!(!yaml.contains("body"));
    assert!(!yaml.contains("enabled"));
}

#[test]
fn method_parsing_ignores_case() {
    assert_eq!(HttpMethod::parse("patch"), Some(HttpMethod::Patch));
    assert_eq!(HttpMethod::parse(" GET "), Some(HttpMethod::Get));
    assert_eq!(HttpMethod::parse("FETCH"), None);
}

#[test]
fn request_ref_key_round_trips() {
    let nested = RequestRef::new("pedidos/admin", "criar-pedido");
    assert_eq!(nested.key(), "pedidos/admin/criar-pedido");
    assert_eq!(RequestRef::from_key(&nested.key()), nested);
    let root = RequestRef::new("", "login");
    assert_eq!(root.key(), "login");
    assert_eq!(RequestRef::from_key("login"), root);
    assert_eq!(root.relative_path(), "login.yaml");
}

#[test]
fn variable_kind_follows_fields() {
    let mut variable = Variable {
        name: "token".to_owned(),
        ..Default::default()
    };
    assert_eq!(variable.kind(), VariableKind::Manual);
    variable.from = Some(ChainedSource {
        request: "auth/login".to_owned(),
        path: "$.token".to_owned(),
    });
    assert_eq!(variable.kind(), VariableKind::Chained);
    variable.secret = true;
    assert_eq!(variable.kind(), VariableKind::Secret);
}

#[test]
fn secret_variable_never_serializes_a_value_field_when_empty() {
    let environment = Environment {
        id: "local".to_owned(),
        name: "Local".to_owned(),
        color: Some("#5FCB8E".to_owned()),
        variables: vec![Variable {
            name: "password".to_owned(),
            secret: true,
            ..Default::default()
        }],
    };
    let yaml = serde_yaml::to_string(&environment).unwrap();
    assert!(yaml.contains("secret: true"));
    assert!(!yaml.contains("value"));
    let parsed: Environment = serde_yaml::from_str(&yaml).unwrap();
    assert_eq!(parsed.variables, environment.variables);
}
