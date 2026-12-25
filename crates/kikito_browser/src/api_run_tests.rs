use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

use super::*;
use crate::api_edit::save;

/// Answers one request per item of `bodies` and returns what it received.
fn server(bodies: Vec<&'static str>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        bodies
            .into_iter()
            .map(|body| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut received, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    received.push_str(&line);
                }
                let mut content = vec![0; length];
                reader.read_exact(&mut content).unwrap();
                received.push_str(&String::from_utf8(content).unwrap());
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                received
            })
            .collect()
    });
    (address, thread)
}

#[test]
fn a_login_feeds_the_next_request_and_secrets_stay_hidden() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let (address, received) = server(vec![
        r#"{"token":"tk-123","eco":"senha-do-admin"}"#,
        r#"{"id":7}"#,
    ]);
    save(&json!({
        "project": folder,
        "environments": [{ "name": "Base", "variables": [
            { "name": "baseUrl", "value": address },
            { "name": "senhaAdmin", "secret": true, "value": "senha-do-admin" },
            { "name": "token", "from": { "request": "Entrar", "path": "$.token" } },
        ] }],
        "requests": [
            { "name": "Entrar", "method": "POST", "url": "/login",
              "body": { "password": "{{senhaAdmin}}" }, "tests": "status == 200\njson $.token == \"x\"" },
            { "name": "Cliente", "url": "/clientes/{id}", "auth": { "type": "bearer" } },
        ],
    }))
    .unwrap();
    let call = |request: &str, variables: Value| {
        run(&json!({ "project": folder, "request": request, "variables": variables }))
    };

    let error = call("Cliente", json!({})).unwrap_err();
    assert!(error.contains("id: não existe em Base"), "{error}");
    assert!(
        error.contains("token: vem da resposta de «entrar»"),
        "{error}"
    );

    let login = call("POST /login", json!({})).unwrap();
    assert!(!login.contains("senha-do-admin"), "{login}");
    assert!(login.contains("\"passed\": true") && login.contains("\"passed\": false"));
    let client = call("Cliente", json!({ "id": 7 })).unwrap();
    assert!(client.contains("\"status\": \"200 OK\""), "{client}");
    assert!(client.ends_with(r#"{"id":7}"#), "{client}");

    let received = received.join().unwrap();
    assert!(received[0].contains("senha-do-admin"));
    assert!(received[1].starts_with("GET /clientes/7 "));
    assert!(
        received[1]
            .to_lowercase()
            .contains("authorization: bearer tk-123")
    );
    let history = storage::load_history(project.path());
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].source, HistorySource::Agent);
    assert_eq!(history[0].url, "{{baseUrl}}/clientes/{{id}}");
}

#[test]
fn a_secret_without_a_local_value_is_explained() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    save(&json!({
        "project": folder,
        "requests": [{ "name": "A", "url": "/a", "auth": { "type": "bearer" } }],
    }))
    .unwrap();
    let error = run(&json!({ "project": folder, "request": "A" })).unwrap_err();
    assert!(error.contains("Cofre"), "{error}");
}

#[test]
fn an_oauth2_token_is_asked_for_and_stays_hidden() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let (address, received) = server(vec![
        r#"{"access_token":"token-da-maquina","expires_in":3600}"#,
        r#"{"eco":"token-da-maquina"}"#,
    ]);
    save(&json!({
        "project": folder,
        "requests": [{ "name": "Perfil", "url": format!("{address}/perfil"), "auth": {
            "type": "oauth2",
            "grant": "client_credentials",
            "token_url": format!("{address}/token"),
            "client_id": "kikito",
        } }],
    }))
    .unwrap();
    let shown = run(&json!({ "project": folder, "request": "Perfil" })).unwrap();
    assert!(shown.contains("\"status\": \"200 OK\""), "{shown}");
    assert!(!shown.contains("token-da-maquina"), "{shown}");
    let received = received.join().unwrap();
    assert!(received[1].contains("Bearer token-da-maquina"));
    let history = std::fs::read_to_string(project.path().join(".kikito/api/.local/history.json"));
    assert!(!history.unwrap().contains("token-da-maquina"));
}

#[test]
fn cookies_are_kept_between_runs_without_showing_up() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let (address, received) = server(vec!["{}", "{}", "{}"]);
    save(&json!({
        "project": folder,
        "requests": [{ "name": "Painel", "url": format!("{address}/painel") }],
    }))
    .unwrap();
    let call = |extra: Value| {
        let mut arguments = json!({ "project": folder, "request": "Painel" });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        run(&arguments).unwrap()
    };
    call(json!({}));
    let collection = edit::open(project.path(), None).unwrap();
    let environment = &collection.default_environment().unwrap().id;
    storage::update_cookies(project.path(), |cookies| {
        let place = kikito_api::session::place(&collection.slug, environment);
        cookies.entry(place).or_default().receive(
            "sid=sessao-secreta-1; Path=/",
            &address.parse().unwrap(),
            0,
        );
    })
    .unwrap();
    let shown = call(json!({}));
    assert!(shown.contains("\"sid\""), "{shown}");
    assert!(!shown.contains("sessao-secreta-1"), "{shown}");
    call(json!({ "clear_cookies": true }));
    let received = received.join().unwrap();
    assert!(received[1].contains("sid=sessao-secreta-1"));
    assert!(!received[2].contains("sid="));
}

#[test]
fn the_graphql_schema_comes_as_text() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let (address, received) = server(vec![
        r#"{"data":{"__schema":{"queryType":{"name":"Query"},"types":[
            {"kind":"OBJECT","name":"Query","fields":[
                {"name":"ola","args":[],"type":{"kind":"SCALAR","name":"String"}}
            ]}
        ]}}}"#,
    ]);
    save(&json!({
        "project": folder,
        "requests": [{
            "name": "Olá",
            "url": format!("{address}/graphql"),
            "body": { "type": "graphql", "content": "{ ola }" },
        }],
    }))
    .unwrap();
    let schema = run(&json!({ "project": folder, "request": "Olá", "graphql_schema": true }));
    let schema = schema.unwrap();
    assert!(
        schema.contains("type Query {\n  ola: String\n}"),
        "{schema}"
    );
    assert!(received.join().unwrap()[0].contains("IntrospectionQuery"));
}

#[test]
fn a_websocket_conversation_comes_as_text() {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("ws://{}/avisos", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        while let Ok(message) = socket.read() {
            if let tungstenite::Message::Text(text) = message {
                let _ = socket.send(tungstenite::Message::Text(format!("eco {text}")));
            }
        }
    });
    save(&json!({
        "project": folder,
        "requests": [{ "name": "Avisos", "method": "WS", "url": address }],
        "environments": [{
            "name": "Base",
            "variables": [{ "name": "senhaDoCanal", "value": "segredo-do-canal", "secret": true }],
        }],
    }))
    .unwrap();
    let talk = run(&json!({
        "project": folder,
        "request": "Avisos",
        "messages": [{ "canal": "vendas" }, "entrar {{senhaDoCanal}}"],
        "wait_messages": 2,
    }))
    .unwrap();
    server.join().unwrap();
    assert!(talk.contains(r#"↑ {"canal":"vendas"}"#), "{talk}");
    assert!(talk.contains(r#"↓ eco {"canal":"vendas"}"#), "{talk}");
    assert!(talk.contains("↓ eco entrar"), "{talk}");
    assert!(!talk.contains("segredo-do-canal"), "{talk}");
    let history = storage::load_history(project.path());
    assert_eq!(history[0].status, Some(101));
}
