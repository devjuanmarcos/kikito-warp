use std::path::Path;

use futures::executor::block_on;

use super::*;
use crate::format::{ChatContent, agent_message, timeline};
use crate::model::{ApiRequest, OAuth2Config};
use crate::test_server::{ok, serve};

const TIMEOUT: Duration = Duration::from_secs(20);

fn session(project: &Path, environment: &str) -> Session {
    Session::new(project.to_owned(), "loja-api", environment)
}

fn request(server: &str, grant: OAuth2Grant) -> ApiRequest {
    ApiRequest {
        name: "Perfil".to_owned(),
        url: format!("{server}/perfil"),
        auth: RequestAuth::OAuth2(OAuth2Config {
            grant,
            authorize_url: format!("{server}/authorize"),
            token_url: format!("{server}/token"),
            client_id: "kikito".to_owned(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn client(request: &ApiRequest) -> Client {
    match &request.auth {
        RequestAuth::OAuth2(config) => Client::resolve(config, &Scope::default()).unwrap(),
        RequestAuth::None | RequestAuth::Bearer { .. } | RequestAuth::Basic { .. } => {
            panic!("sem OAuth 2.0")
        }
    }
}

fn send(session: &Session, request: &ApiRequest) -> Sent {
    let scope = Scope::default();
    let prepared = http::prepare(request, &scope).unwrap();
    block_on(session.send(&request.auth, &scope, prepared, TIMEOUT))
}

fn token(access: &str, refresh: Option<&str>, expires_at: Option<i64>) -> Token {
    Token {
        access_token: access.to_owned(),
        refresh_token: refresh.map(str::to_owned),
        expires_at,
    }
}

#[test]
fn client_credentials_need_no_click_and_are_reused() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![
        ok(r#"{"access_token":"token-da-maquina","expires_in":3600}"#),
        ok("{}"),
        ok("{}"),
    ]);
    let request = request(&server, OAuth2Grant::ClientCredentials);
    let session = session(project.path(), "local");
    let sent = send(&session, &request);
    assert_eq!(sent.result.as_ref().unwrap().status, 200);
    assert_eq!(sent.hidden, ["token-da-maquina"]);
    send(&session, &request).result.unwrap();

    let received = received.join().unwrap();
    assert!(received[0].starts_with("POST /token"));
    for call in &received[1..] {
        assert!(call.starts_with("GET /perfil"));
        let call = call.to_lowercase();
        assert!(call.contains("authorization: bearer token-da-maquina"));
    }

    let mut scope = Scope::default();
    sent.hidden.iter().for_each(|value| scope.hide(value));
    let response = sent.result.unwrap();
    let shown = [
        timeline(&sent.prepared, &response, "Local", &scope),
        agent_message(
            ChatContent::RequestAndResponse,
            "Perfil",
            "Local",
            &sent.prepared,
            Some(&response),
            &scope,
        ),
    ];
    for text in shown {
        assert!(!text.contains("token-da-maquina"), "{text}");
    }
}

#[test]
fn an_expired_token_is_renewed_before_the_request() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![
        ok(r#"{"access_token":"novo","refresh_token":"rt-2","expires_in":3600}"#),
        ok("{}"),
    ]);
    let request = request(&server, OAuth2Grant::AuthorizationCode);
    let session = session(project.path(), "local");
    let client = client(&request);
    session
        .store(&client, &token("velho", Some("rt-1"), Some(1)))
        .unwrap();
    send(&session, &request).result.unwrap();
    let received = received.join().unwrap();
    assert!(received[0].contains("refresh_token=rt-1"));
    assert!(received[1].to_lowercase().contains("bearer novo"));
    let stored = session.stored(&client).unwrap();
    assert_eq!(stored.refresh_token.as_deref(), Some("rt-2"));
}

#[test]
fn a_refused_renewal_asks_for_the_login_and_is_not_repeated() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![
        "400 Bad Request\n\n{\"error\":\"invalid_grant\"}".to_owned(),
    ]);
    let request = request(&server, OAuth2Grant::AuthorizationCode);
    let session = session(project.path(), "local");
    session
        .store(&client(&request), &token("velho", Some("rt-1"), Some(1)))
        .unwrap();
    let error = send(&session, &request).result.unwrap_err();
    assert!(error.contains("entre de novo"), "{error}");
    received.join().unwrap();
    let error = send(&session, &request).result.unwrap_err();
    assert!(error.contains("não deu renovação"), "{error}");
}

#[test]
fn each_environment_has_its_own_login() {
    let project = tempfile::tempdir().unwrap();
    let request = request("http://localhost:1", OAuth2Grant::AuthorizationCode);
    let client = client(&request);
    let (local, staging) = (
        session(project.path(), "local"),
        session(project.path(), "staging"),
    );
    local.store(&client, &token("a", None, None)).unwrap();
    let error = send(&staging, &request).result.unwrap_err();
    assert!(error.contains("Falta entrar"), "{error}");
    assert!(local.stored(&client).is_some());

    let ignored = std::fs::read_to_string(project.path().join(".kikito/api/.gitignore")).unwrap();
    assert!(ignored.contains(".local/"));

    staging.store(&client, &token("b", None, None)).unwrap();
    local.log_out(&client).unwrap();
    assert!(local.stored(&client).is_none());
    assert!(staging.stored(&client).is_some());
    storage::forget_sessions(project.path(), "loja-api", Some("staging")).unwrap();
    assert!(staging.stored(&client).is_none());
}

#[test]
fn a_header_written_by_the_user_goes_before_the_login() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![ok("{}")]);
    let mut request = request(&server, OAuth2Grant::AuthorizationCode);
    request
        .headers
        .push(crate::model::KeyValue::new("Authorization", "Bearer meu"));
    send(&session(project.path(), "local"), &request)
        .result
        .unwrap();
    assert!(received.join().unwrap()[0].contains("Bearer meu"));
}
