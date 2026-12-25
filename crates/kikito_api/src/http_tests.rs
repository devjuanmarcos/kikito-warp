use super::*;
use crate::model::{Environment, KeyValue, RequestBody, Variable};
use crate::variables::ValueSource;

struct NoValues;

impl ValueSource for NoValues {
    fn secret(&self, _: &str, _: &str) -> Option<String> {
        None
    }

    fn chained(&self, _: &str) -> Option<String> {
        None
    }
}

fn scope() -> Scope {
    let mut base = Environment::new("base", "Base");
    base.variables = vec![
        Variable {
            name: "baseUrl".to_owned(),
            value: "http://localhost:4000".to_owned(),
            ..Default::default()
        },
        Variable {
            name: "token".to_owned(),
            value: "abc".to_owned(),
            ..Default::default()
        },
    ];
    Scope::build(Some(&base), None, &NoValues)
}

#[test]
fn prepare_substitutes_url_params_and_bearer_auth() {
    let mut request = ApiRequest::new("Listar");
    request.url = "{{baseUrl}}/v1/orders".to_owned();
    request.params = vec![
        KeyValue::new("page", "1"),
        KeyValue {
            name: "off".to_owned(),
            value: "x".to_owned(),
            enabled: false,
        },
        KeyValue::new("q", "a b"),
    ];
    request.auth = RequestAuth::Bearer {
        token: "{{token}}".to_owned(),
    };
    let prepared = prepare(&request, &scope()).unwrap();
    assert_eq!(prepared.url, "http://localhost:4000/v1/orders?page=1&q=a+b");
    assert_eq!(prepared.header("authorization"), Some("Bearer abc"));
    assert!(prepared.body.is_none());
    assert!(prepared.undefined.is_empty());
}

#[test]
fn prepare_reports_undefined_variables_and_adds_scheme() {
    let mut request = ApiRequest::new("Buscar");
    request.url = "localhost:4000/v1/orders/{{orderId}}".to_owned();
    let prepared = prepare(&request, &scope()).unwrap();
    assert!(prepared.url.starts_with("http://localhost:4000/v1/orders/"));
    assert_eq!(prepared.undefined, vec!["orderId".to_owned()]);
}

#[test]
fn a_path_without_a_server_is_not_sent_to_a_host_named_after_it() {
    let mut request = ApiRequest::new("A");
    request.url = "/clientes".to_owned();
    let error = prepare(&request, &Scope::default()).unwrap_err();
    assert!(error.contains("sem servidor"), "{error}");
}

#[test]
fn prepare_rejects_empty_and_invalid_urls() {
    let mut request = ApiRequest::new("Vazia");
    request.url = "  ".to_owned();
    assert!(prepare(&request, &scope()).is_err());
    request.url = "http://[::1".to_owned();
    assert!(prepare(&request, &scope()).is_err());
}

#[test]
fn json_body_gets_content_type_unless_set() {
    let mut request = ApiRequest::new("Criar");
    request.method = HttpMethod::Post;
    request.body = RequestBody {
        kind: BodyKind::Json,
        content: "{\"t\": \"{{token}}\"}".to_owned(),
        ..Default::default()
    };
    let prepared = prepare(&request, &scope()).unwrap();
    assert_eq!(prepared.body.as_deref(), Some("{\"t\": \"abc\"}"));
    assert_eq!(prepared.header("content-type"), Some("application/json"));

    request.headers = vec![KeyValue::new("Content-Type", "application/vnd.api+json")];
    let prepared = prepare(&request, &scope()).unwrap();
    assert_eq!(
        prepared.header("content-type"),
        Some("application/vnd.api+json")
    );
    assert_eq!(
        prepared
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .count(),
        1
    );
}

#[test]
fn form_body_is_url_encoded() {
    let mut request = ApiRequest::new("Form");
    request.method = HttpMethod::Post;
    request.body = RequestBody {
        kind: BodyKind::Form,
        content: "nome=João Silva\n# ignorado=1\ntoken={{token}}".to_owned(),
        ..Default::default()
    };
    let prepared = prepare(&request, &scope()).unwrap();
    assert_eq!(
        prepared.body.as_deref(),
        Some("nome=Jo%C3%A3o+Silva&token=abc")
    );
}

#[test]
fn basic_auth_is_base64_encoded() {
    let mut request = ApiRequest::new("Basic");
    request.url = "http://localhost/".to_owned();
    request.auth = RequestAuth::Basic {
        username: "dev".to_owned(),
        password: "{{token}}".to_owned(),
    };
    let prepared = prepare(&request, &scope()).unwrap();
    assert_eq!(prepared.header("Authorization"), Some("Basic ZGV2OmFiYw=="));
}

#[test]
fn key_values_round_trip_through_text() {
    let text = "Content-Type: application/json\n# X-Debug: 1\n\nAuthorization: Bearer a:b";
    let values = parse_key_values(text, ':');
    assert_eq!(values.len(), 3);
    assert!(!values[1].enabled);
    assert_eq!(values[2].value, "Bearer a:b");
    assert_eq!(
        format_key_values(&values, ": "),
        "Content-Type: application/json\n# X-Debug: 1\nAuthorization: Bearer a:b"
    );
    let params = parse_key_values("page=1\n// q=x", '=');
    assert_eq!(params[0], KeyValue::new("page", "1"));
    assert!(!params[1].enabled);
}

fn response(headers: Vec<(&str, &str)>, body: &str) -> ApiResponse {
    ApiResponse {
        status: 200,
        reason: "OK".to_owned(),
        http_version: "HTTP/1.1".to_owned(),
        headers: headers
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
        truncated: false,
        elapsed_ms: 12,
        final_url: "http://localhost/".to_owned(),
        redirects: Vec::new(),
    }
}

fn login() -> PreparedRequest {
    PreparedRequest {
        method: HttpMethod::Post,
        url: "http://localhost:4000/v1/login?a=1".to_owned(),
        headers: vec![
            ("Authorization".to_owned(), "Bearer abc".to_owned()),
            ("X-Api-Key".to_owned(), "chave".to_owned()),
            ("X-Auth-Token".to_owned(), "abc".to_owned()),
            ("Accept".to_owned(), "*/*".to_owned()),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ],
        body: Some("{}".to_owned()),
        undefined: Vec::new(),
    }
}

#[test]
fn redirects_follow_the_method_rules() {
    let found = redirected(&login(), 302, Some("../painel")).unwrap();
    assert_eq!(found.url, "http://localhost:4000/painel");
    assert_eq!(found.method, HttpMethod::Get);
    assert_eq!(found.body, None);
    assert_eq!(found.header("content-type"), None);
    assert_eq!(found.header("x-api-key"), Some("chave"));

    let temporary = redirected(&login(), 307, Some("/v2/login")).unwrap();
    assert_eq!(temporary.method, HttpMethod::Post);
    assert_eq!(temporary.body.as_deref(), Some("{}"));

    assert_eq!(redirected(&login(), 302, None), None);
    assert_eq!(redirected(&login(), 304, Some("/x")), None);
    assert_eq!(redirected(&login(), 302, Some("file:///etc/hosts")), None);
}

#[test]
fn redirects_to_another_host_lose_the_credentials() {
    for address in ["https://outro.dev/", "http://localhost:5000/"] {
        let next = redirected(&login(), 307, Some(address)).unwrap();
        let names: Vec<&str> = next.headers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["Accept", "Content-Type"]);
    }
}

#[test]
fn cookies_of_redirects_are_kept() {
    let mut response = response(vec![("set-cookie", "tema=escuro")], "");
    response.redirects.push(Redirect {
        status: 302,
        url: "http://localhost/login".to_owned(),
        set_cookies: vec!["sid=abc; HttpOnly".to_owned()],
    });
    let names: Vec<String> = response
        .cookies()
        .into_iter()
        .map(|cookie| cookie.name)
        .collect();
    assert_eq!(names, ["sid", "tema"]);
}

#[test]
fn long_bodies_are_cut_between_characters() {
    let mut body = Vec::new();
    assert!(!append_up_to(&mut body, b"abc", 4));
    assert!(append_up_to(&mut body, "ção".as_bytes(), 4));
    assert_eq!(body, b"abc");
    let mut whole = Vec::new();
    assert!(!append_up_to(&mut whole, b"abcd", 4));
    assert_eq!(whole, b"abcd");
}

#[test]
fn response_helpers_read_headers_cookies_and_json() {
    let response = response(
        vec![
            ("Content-Type", "application/json; charset=utf-8"),
            ("set-cookie", "sid=abc; Path=/; HttpOnly"),
        ],
        "{\"id\": 1}",
    );
    assert_eq!(response.status_line(), "200 OK");
    assert!(!response.is_binary());
    assert_eq!(response.json().unwrap()["id"], 1);
    let cookies = response.cookies();
    assert_eq!(cookies.len(), 1);
    assert_eq!(cookies[0].name, "sid");
    assert_eq!(cookies[0].attributes, "Path=/; HttpOnly");
}

#[test]
fn images_are_binary() {
    assert!(response(vec![("content-type", "image/png")], "x").is_binary());
    assert!(!response(vec![], "texto").is_binary());
}

#[test]
fn status_classes() {
    assert_eq!(StatusClass::of(204), StatusClass::Success);
    assert_eq!(StatusClass::of(302), StatusClass::Redirect);
    assert_eq!(StatusClass::of(409), StatusClass::ClientError);
    assert_eq!(StatusClass::of(503), StatusClass::ServerError);
}
