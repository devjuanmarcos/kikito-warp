use super::*;
use crate::api_client::model::{Environment, Variable};
use crate::api_client::variables::ValueSource;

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
        elapsed_ms: 84,
        final_url: "http://localhost:4000/auth/login?key=chave-super-secreta".to_owned(),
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
