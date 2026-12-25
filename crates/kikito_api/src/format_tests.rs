use super::*;
use crate::model::{Environment, Variable};
use crate::variables::ValueSource;

struct Secrets;

impl ValueSource for Secrets {
    fn secret(&self, _: &str, name: &str) -> Option<String> {
        (name == "apiKey").then(|| "chave-super-secreta".to_owned())
    }

    fn chained(&self, _: &str) -> Option<String> {
        None
    }
}

fn scope() -> Scope {
    let mut base = Environment::new("base", "Base");
    base.variables = vec![Variable {
        name: "apiKey".to_owned(),
        secret: true,
        ..Default::default()
    }];
    Scope::build(Some(&base), None, &Secrets)
}

fn prepared() -> PreparedRequest {
    PreparedRequest {
        method: HttpMethod::Post,
        url: "http://localhost:4000/auth/login?key=chave-super-secreta".to_owned(),
        headers: vec![
            ("Authorization".to_owned(), "Bearer eyJ.abc".to_owned()),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ],
        body: Some("{\"email\":\"dev@x\",\"password\":\"hunter2\"}".to_owned()),
        undefined: Vec::new(),
    }
}

fn response(body: &str) -> ApiResponse {
    ApiResponse {
        status: 200,
        reason: "OK".to_owned(),
        http_version: "HTTP/1.1".to_owned(),
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body: body.as_bytes().to_vec(),
        truncated: false,
        elapsed_ms: 84,
        final_url: "http://localhost:4000/auth/login?key=chave-super-secreta".to_owned(),
        redirects: Vec::new(),
    }
}

#[test]
fn sizes_use_decimal_comma() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(412), "0,4 KB");
    assert_eq!(size(1214), "1,2 KB");
    assert_eq!(size(3 * 1024 * 1024), "3,0 MB");
}

#[test]
fn durations() {
    assert_eq!(duration(84), "84 ms");
    assert_eq!(duration(1300), "1,3 s");
}

#[test]
fn relative_times() {
    assert_eq!(relative_time(100, 90), "agora");
    assert_eq!(relative_time(1000, 1000 - 180), "há 3 min");
    assert_eq!(relative_time(10_000, 10_000 - 7200), "há 2 h");
    assert_eq!(relative_time(200_000, 200_000 - 90_000), "ontem");
    assert_eq!(
        relative_time(1_000_000, 1_000_000 - 4 * 86_400),
        "há 4 dias"
    );
    assert_eq!(relative_time(0, 100), "agora");
}

#[test]
fn url_parts() {
    assert_eq!(
        url_path("http://localhost:4000/v1/orders?x=1"),
        "/v1/orders?x=1"
    );
    assert_eq!(url_path("https://exemplo.dev"), "/");
    assert_eq!(
        host("https://staging.exemplo.dev/v1"),
        "staging.exemplo.dev"
    );
}

#[test]
fn pretty_json_only_for_json() {
    assert_eq!(pretty_json("{\"a\":1}").unwrap(), "{\n  \"a\": 1\n}");
    assert!(pretty_json("<html>").is_none());
}

#[test]
fn pretty_json_keeps_order_numbers_and_strings() {
    let text = r#"{"z":12345678901234567890123,"a":[1.10,{ }, [ ]],"s":"{\"x\": [1,2]}"}"#;
    assert_eq!(
        pretty_json(text).unwrap(),
        "{\n  \"z\": 12345678901234567890123,\n  \"a\": [\n    1.10,\n    {},\n    []\n  ],\n  \
         \"s\": \"{\\\"x\\\": [1,2]}\"\n}"
    );
    let pretty = pretty_json(text).unwrap();
    assert_eq!(pretty_json(&pretty).unwrap(), pretty);
}

#[test]
fn escaped_secrets_in_a_response_are_masked() {
    let message = agent_message(
        ChatContent::RequestAndResponse,
        "Login",
        "Local",
        &prepared(),
        Some(&response("{\"eco\":\"chave\\u002dsuper-secreta\"}")),
        &scope(),
    );
    assert!(!message.contains("secreta"));
}

#[test]
fn a_cut_body_says_so() {
    let mut response = response("{}");
    response.truncated = true;
    assert_eq!(body_size(&response), "0,0 KB (cortado)");
}

#[test]
fn timeline_masks_what_comes_back() {
    let mut response = response("{}");
    response.headers.push((
        "location".to_owned(),
        "/x?key=chave-super-secreta".to_owned(),
    ));
    response.final_url = "http://localhost:4000/x?key=chave-super-secreta".to_owned();
    let text = timeline(&prepared(), &response, "Local", &scope());
    assert!(text.contains("* Redirecionado para http://localhost:4000/x?key="));
    assert!(!text.contains("chave-super-secreta"));
}

#[test]
fn redacted_curl_masks_credentials() {
    let command = curl(&prepared(), &scope(), true);
    assert!(command.starts_with("curl \\\n  -X POST"));
    assert!(command.contains(&format!("Authorization: Bearer {REDACTED}")));
    assert!(!command.contains("chave-super-secreta"));
    assert!(!command.contains("hunter2"));
    let raw = curl(&prepared(), &scope(), false);
    assert!(raw.contains("Bearer eyJ.abc"));
    assert!(raw.contains("hunter2"));
}

#[test]
fn shell_quoting_escapes_single_quotes() {
    assert_eq!(shell_quote("it's"), "'it'\\''s'");
}

#[test]
fn agent_message_redacts_and_includes_response() {
    let message = agent_message(
        ChatContent::RequestAndResponse,
        "Login",
        "Local",
        &prepared(),
        Some(&response("{\"token\":\"t\",\"password\":\"p\"}")),
        &scope(),
    );
    assert!(message.contains("Login (variáveis: Local)"));
    assert!(message.contains("POST http://localhost:4000/auth/login"));
    assert!(message.contains("Resposta: 200 OK · 84 ms"));
    assert!(!message.contains("hunter2"));
    assert!(!message.contains("eyJ.abc"));
    assert!(!message.contains("\"p\""));
    assert!(message.contains("\"token\": \"t\""));

    let request_only = agent_message(
        ChatContent::RequestOnly,
        "Login",
        "Local",
        &prepared(),
        Some(&response("{}")),
        &scope(),
    );
    assert!(!request_only.contains("Resposta:"));
    let as_curl = agent_message(
        ChatContent::Curl,
        "Login",
        "Local",
        &prepared(),
        None,
        &scope(),
    );
    assert!(as_curl.contains("```bash\ncurl"));
}

#[test]
fn timeline_lists_both_sides() {
    let text = timeline(&prepared(), &response("{}"), "Local", &scope());
    assert!(text.contains("> POST /auth/login"));
    assert!(text.contains(&format!("> Authorization: Bearer {REDACTED}")));
    assert!(text.contains("< HTTP/1.1 200 OK"));
    assert!(text.contains("* Resposta recebida em 84 ms"));
    assert!(!text.contains("chave-super-secreta"));
}

#[test]
fn a_received_cookie_shows_only_its_name_and_attributes() {
    let show = |name: &str, value: &str| response_header(name, value, &Scope::default());
    assert_eq!(
        show("Set-Cookie", "sid=abc; Path=/; HttpOnly"),
        "sid=••••••; Path=/; HttpOnly"
    );
    assert_eq!(show("set-cookie", "abc"), REDACTED);
    assert_eq!(show("etag", "abc"), "abc");
}

#[test]
fn a_message_is_masked_in_one_line() {
    assert_eq!(
        redact_message("{ \"b\": 1, \"a\": 2 }"),
        "{ \"b\": 1, \"a\": 2 }"
    );
    assert_eq!(redact_message("texto solto"), "texto solto");
    let masked = redact_message("{ \"password\": \"abc123\", \"id\": 1 }");
    assert!(
        !masked.contains("abc123") && !masked.contains('\n'),
        "{masked}"
    );
}

#[test]
fn only_the_scheme_and_the_cookie_names_are_shown() {
    let masked = redact_header_value("Cookie", "sid=abc123; tema=escuro");
    assert_eq!(masked, format!("sid={REDACTED}; tema={REDACTED}"));
    let masked = redact_header_value("authorization", "Bearer abc123");
    assert_eq!(masked, format!("Bearer {REDACTED}"));
    assert_eq!(redact_header_value("X-Api-Key", "abc 123"), REDACTED);
}
