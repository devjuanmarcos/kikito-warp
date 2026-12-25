use super::*;
use crate::model::{HttpMethod, RequestBody};
use crate::storage::default_collection;

fn vault() -> Vault {
    Vault::new(&default_collection("x"), &ChainedValues::default())
}

fn with_body(kind: BodyKind, content: &str) -> ApiRequest {
    ApiRequest {
        name: "Login".to_owned(),
        method: HttpMethod::Post,
        url: "{{baseUrl}}/login".to_owned(),
        body: RequestBody {
            kind,
            content: content.to_owned(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[test]
fn credential_names_are_recognized() {
    for name in [
        "password",
        "newPassword",
        "confirm_password",
        "passwordConfirmation",
        "senha",
        "senhaAtual",
        "accessToken",
        "refresh_token",
        "API_KEY",
        "apiKey",
        "X-Api-Key",
        "clientSecret",
        "jwt",
    ] {
        assert!(is_secret_name(name), "{name}");
    }
    for name in [
        "tokenUrl",
        "passwordMinLength",
        "maxTokens",
        "pageToken",
        "key",
        "author",
        "baseUrl",
        "",
        "tokenExpiration",
        "secretaria",
    ] {
        assert!(!is_secret_name(name), "{name}");
    }
}

#[test]
fn literal_credentials_become_variables() {
    let mut vault = vault();
    let mut login = with_body(
        BodyKind::Json,
        r#"{ "email": "a@b.com", "password" : "s3nh@\"x", "age": 3, "ref": {{id}} }"#,
    );
    login.url = "https://user:pw12@host/x?api_key=k-1&page=2".to_owned();
    login.headers = vec![
        KeyValue {
            name: "Authorization".into(),
            value: "Bearer abc".into(),
            enabled: true,
        },
        KeyValue {
            name: "Accept".into(),
            value: "text/plain".into(),
            enabled: true,
        },
    ];
    vault.protect(&mut login);
    assert_eq!(
        login.body.content,
        r#"{ "email": "a@b.com", "password" : "{{password-2}}", "age": 3, "ref": {{id}} }"#
    );
    assert_eq!(login.headers[0].value, "Bearer {{token}}");
    assert_eq!(login.headers[1].value, "text/plain");
    assert_eq!(
        login.url,
        "https://user:{{password}}@host/x?api_key={{api_key}}&page=2"
    );
    let stored: Vec<_> = vault
        .stored()
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        stored,
        [
            ("token", "abc"),
            ("password", "pw12"),
            ("api_key", "k-1"),
            ("password-2", r#"s3nh@\"x"#),
        ]
    );
}

#[test]
fn a_known_value_uses_the_same_variable_again() {
    let mut vault = vault();
    let mut first = with_body(BodyKind::Form, "user=ana\nsenha=segredo-forte");
    let mut second = with_body(BodyKind::Text, "a senha é segredo-forte");
    vault.protect(&mut first);
    vault.protect(&mut second);
    assert_eq!(first.body.content, "user=ana\nsenha={{senha}}");
    assert_eq!(second.body.content, "a senha é {{senha}}");
    assert_eq!(vault.stored().len(), 1);
}

#[test]
fn placeholders_leave_the_variable_empty() {
    let mut vault = vault();
    let mut login = with_body(BodyKind::Json, r#"{"password":"string"}"#);
    vault.protect(&mut login);
    assert_eq!(login.body.content, r#"{"password":"{{password}}"}"#);
    assert_eq!(vault.created(), ["password"]);
    assert!(vault.stored().is_empty());
}

#[test]
fn tokens_are_recognized_by_their_shape() {
    let mut vault = vault();
    let mut request = with_body(
        BodyKind::Text,
        "x eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.abc-_1 y",
    );
    request.tests = "body contains \"ghp_0123456789abcdefghijABCDEFGHIJ\"".to_owned();
    vault.protect(&mut request);
    assert_eq!(request.body.content, "x {{token}} y");
    assert_eq!(request.tests, "body contains \"{{token-2}}\"");
    assert!(!has_token("uma-frase-qualquer com sk-curto"));
}

#[test]
fn a_graphql_login_keeps_no_password() {
    let mut vault = vault();
    let mut login = with_body(
        BodyKind::Graphql,
        r#"mutation { entrar(email: "a@b.com", senha: "abc-1234") { id } }"#,
    );
    login.body.variables = r#"{"password": "outra-senha"}"#.to_owned();
    vault.protect(&mut login);
    assert_eq!(
        login.body.content,
        r#"mutation { entrar(email: "a@b.com", senha: "{{senha}}") { id } }"#
    );
    assert_eq!(login.body.variables, r#"{"password": "{{password}}"}"#);
    assert_eq!(names_used(&login), ["baseUrl", "senha", "password"]);
}
