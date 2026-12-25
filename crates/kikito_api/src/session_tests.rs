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

fn plain(url: String) -> ApiRequest {
    ApiRequest {
        name: "A".to_owned(),
        url,
        ..Default::default()
    }
}

#[test]
fn cookies_go_back_and_each_environment_has_its_own() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![
        "302 Found\nLocation: /painel\nSet-Cookie: sid=sessao-secreta-1; Path=/; HttpOnly\n\n"
            .to_owned(),
        "200 OK\nSet-Cookie: tema=escuro\n\n{}".to_owned(),
        ok("{}"),
        ok("{}"),
        ok("{}"),
        ok("{}"),
    ]);
    let local = session(project.path(), "local");
    let login = send(&local, &plain(format!("{server}/login")));
    let again = send(&local, &plain(format!("{server}/painel")));
    send(
        &session(project.path(), "staging"),
        &plain(format!("{server}/painel")),
    );
    let mut written = plain(format!("{server}/painel"));
    written
        .headers
        .push(crate::model::KeyValue::new("Cookie", "meu=1"));
    send(&local, &written);
    local.clear_cookies().unwrap();
    send(&local, &plain(format!("{server}/painel")));

    let received: Vec<Option<String>> = received
        .join()
        .unwrap()
        .iter()
        .map(|call| {
            let line = call
                .lines()
                .find(|line| line.to_lowercase().starts_with("cookie:"))?;
            Some(line.split_once(':').unwrap().1.trim().to_owned())
        })
        .collect();
    let both = "sid=sessao-secreta-1; tema=escuro";
    assert_eq!(received[0], None);
    assert_eq!(received[1].as_deref(), Some("sid=sessao-secreta-1"));
    assert_eq!(received[2].as_deref(), Some(both));
    assert_eq!(received[3], None);
    assert_eq!(received[4].as_deref(), Some("meu=1"));
    assert_eq!(received[5], None);

    assert!(login.hidden.contains(&"sessao-secreta-1".to_owned()));
    assert_eq!(again.prepared.header("cookie"), Some(both));
    let mut scope = Scope::default();
    again.hidden.iter().for_each(|value| scope.hide(value));
    for sent in [&login, &again] {
        let shown = timeline(
            &sent.prepared,
            sent.result.as_ref().unwrap(),
            "Local",
            &scope,
        );
        assert!(!shown.contains("sessao-secreta-1"), "{shown}");
    }
}

#[test]
fn one_cookie_can_be_removed() {
    let project = tempfile::tempdir().unwrap();
    let (server, received) = serve(vec![
        "200 OK\nSet-Cookie: a=1\nSet-Cookie: b=2\n\n{}".to_owned(),
    ]);
    let local = session(project.path(), "local");
    send(&local, &plain(server)).result.unwrap();
    received.join().unwrap();
    let key = local.cookies().alive(oauth::now()).next().unwrap().key();
    assert_eq!(key.name, "a");
    local.remove_cookie(&key).unwrap();
    let names: Vec<String> = local
        .cookies()
        .alive(oauth::now())
        .map(|cookie| cookie.name.clone())
        .collect();
    assert_eq!(names, ["b"]);
    storage::forget_sessions(project.path(), "loja-api", None).unwrap();
    assert!(local.cookies().is_empty());
}
