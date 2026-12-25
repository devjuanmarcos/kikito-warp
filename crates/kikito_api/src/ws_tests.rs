use std::net::TcpListener;
use std::thread::JoinHandle;

use websocket::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use websocket::tungstenite::protocol::CloseFrame;
use websocket::tungstenite::protocol::frame::coding::CloseCode;
use websocket::tungstenite::{Message as Frame, accept_hdr};

use super::*;
use crate::http::{self, prepare};
use crate::model::{HttpMethod, RequestBody};
use crate::storage;
use crate::test_server::serve;

fn request(url: &str) -> ApiRequest {
    ApiRequest {
        name: "Avisos".to_owned(),
        method: HttpMethod::Ws,
        url: url.to_owned(),
        ..Default::default()
    }
}

/// Repeats what it receives until `last`, then closes with a reason. Returns the headers of the
/// handshake.
fn echo(last: &'static str) -> (String, JoinHandle<Vec<(String, String)>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut headers = Vec::new();
        #[allow(clippy::result_large_err)]
        let keep_headers = |request: &Request, response: Response| -> Result<_, ErrorResponse> {
            for (name, value) in request.headers() {
                headers.push((name.to_string(), value.to_str().unwrap().to_owned()));
            }
            Ok(response)
        };
        let mut socket = accept_hdr(stream, keep_headers).unwrap();
        socket.send(Frame::Binary(vec![1, 2, 3])).unwrap();
        while let Ok(frame) = socket.read() {
            let Frame::Text(text) = frame else {
                continue;
            };
            let _ = socket.send(Frame::Text(format!("eco: {text}")));
            if text == last {
                let _ = socket.close(Some(CloseFrame {
                    code: CloseCode::Policy,
                    reason: "chega".into(),
                }));
            }
        }
        headers
    });
    (address, thread)
}

/// Sends `messages`, hangs up if `hangs_up`, and returns everything that happened.
fn talk_with(
    project: &std::path::Path,
    request: &ApiRequest,
    messages: &[&str],
    hangs_up: bool,
) -> Vec<Event> {
    let scope = Scope::default();
    let prepared = prepare(request, &scope).unwrap();
    let session = Session::new(project.to_owned(), "loja-api", "local");
    let (sender, outgoing) = mpsc::unbounded();
    for message in messages {
        sender.unbounded_send((*message).to_owned()).unwrap();
    }
    let kept = (!hangs_up).then_some(sender);
    let (events, received) = mpsc::channel(8);
    let conversation = converse(
        session,
        request.auth.clone(),
        scope,
        prepared,
        outgoing,
        events,
    );
    let (_, events) =
        futures::executor::block_on(futures::future::join(conversation, received.collect()));
    drop(kept);
    events
}

fn payload(text: &str) -> Payload {
    Payload::of_text(text)
}

#[test]
fn messages_go_both_ways_until_the_server_closes() {
    let project = tempfile::tempdir().unwrap();
    let (address, server) = echo("fim");
    storage::update_cookies(project.path(), |cookies| {
        let jar = cookies.entry("loja-api/local".to_owned()).or_default();
        jar.receive("sid=sessao-secreta-1; Path=/", &address.parse().unwrap(), 0);
    })
    .unwrap();
    let mut request = request(&format!("{address}/avisos"));
    request.auth = RequestAuth::Bearer {
        token: "abc".to_owned(),
    };
    let events = talk_with(project.path(), &request, &["olá", "fim"], false);

    assert_eq!(
        events[0],
        Event::Opened {
            hidden: vec!["sessao-secreta-1".to_owned()]
        }
    );
    let received: Vec<&Payload> = events
        .iter()
        .filter_map(|event| match event {
            Event::Received(payload) => Some(payload),
            Event::Opened { .. } | Event::Sent(_) | Event::Closed(_) | Event::Failed(_) => None,
        })
        .collect();
    assert_eq!(
        received,
        [
            &Payload::of_bytes(&[1, 2, 3]),
            &payload("eco: olá"),
            &payload("eco: fim")
        ]
    );
    assert!(events.contains(&Event::Sent(payload("olá"))));
    let Some(Event::Closed(reason)) = events.last() else {
        panic!("{events:?}");
    };
    assert!(
        reason.contains("1008") && reason.contains("chega"),
        "{reason}"
    );

    let headers = server.join().unwrap();
    let header = |name: &str| {
        let (_, value) = headers.iter().find(|(key, _)| key == name).unwrap();
        value.as_str()
    };
    assert_eq!(header("authorization"), "Bearer abc");
    assert_eq!(header("cookie"), "sid=sessao-secreta-1");
}

#[test]
fn hanging_up_closes_the_connection() {
    let project = tempfile::tempdir().unwrap();
    let (address, server) = echo("");
    let events = talk_with(project.path(), &request(&address), &["olá"], true);
    assert!(events.contains(&Event::Sent(payload("olá"))));
    assert!(
        matches!(events.last(), Some(Event::Closed(_))),
        "{events:?}"
    );
    server.join().unwrap();
}

#[test]
fn an_exchange_hangs_up_after_the_answers_it_wants() {
    let project = tempfile::tempdir().unwrap();
    let run = |wanted: usize, timeout: Duration| {
        let (address, server) = echo("");
        let request = request(&address);
        let scope = Scope::default();
        let prepared = prepare(&request, &scope).unwrap();
        let events = futures::executor::block_on(exchange(
            Session::new(project.path().to_owned(), "loja-api", "local"),
            request.auth.clone(),
            scope,
            prepared,
            vec!["olá".to_owned()],
            wanted,
            timeout,
        ));
        server.join().unwrap();
        events
    };
    let events = run(2, Duration::from_secs(20));
    assert!(events.contains(&Event::Received(payload("eco: olá"))));
    let Some(Event::Closed(reason)) = events.last() else {
        panic!("{events:?}");
    };
    assert!(!reason.contains("Parou de esperar"), "{reason}");

    let events = run(3, Duration::from_secs(1));
    assert!(events.contains(&Event::Received(payload("eco: olá"))));
    let Some(Event::Closed(reason)) = events.last() else {
        panic!("{events:?}");
    };
    assert!(reason.contains("Parou de esperar"), "{reason}");
}

#[test]
fn a_refused_connection_says_why() {
    let project = tempfile::tempdir().unwrap();
    let (address, server) = serve(vec!["401 Unauthorized\n\n".to_owned()]);
    let events = talk_with(project.path(), &request(&address), &[], false);
    server.join().unwrap();
    let [Event::Failed(error)] = &events[..] else {
        panic!("{events:?}");
    };
    assert!(error.contains("401"), "{error}");
}

#[test]
fn the_address_uses_the_websocket_scheme() {
    let address = |url: &str| prepare(&request(url), &Scope::default()).map(|sent| sent.url);
    assert_eq!(address("http://a.com/x").unwrap(), "ws://a.com/x");
    assert_eq!(address("https://a.com/x").unwrap(), "wss://a.com/x");
    assert_eq!(
        address("localhost:4000/x").unwrap(),
        "ws://localhost:4000/x"
    );
    assert_eq!(address("wss://a.com/x").unwrap(), "wss://a.com/x");
    assert!(address("ftp://a.com/x").is_err());

    let mut plain = request("ws://a.com/x");
    plain.method = HttpMethod::Get;
    assert!(
        prepare(&plain, &Scope::default())
            .unwrap_err()
            .contains("WS")
    );
}

#[test]
fn a_websocket_request_is_not_sent_as_http() {
    let mut request = request("ws://127.0.0.1:9/x");
    request.body = RequestBody {
        kind: BodyKind::Json,
        content: "{}".to_owned(),
        ..Default::default()
    };
    let prepared = prepare(&request, &Scope::default()).unwrap();
    assert_eq!(
        (&prepared.body, prepared.header("content-type")),
        (&None, None)
    );
    let result = futures::executor::block_on(http::execute(prepared));
    assert!(result.unwrap_err().contains("WebSocket"));
    assert_eq!(message(&request, &Scope::default()).unwrap(), "{}");
    request.body.content.clear();
    assert!(message(&request, &Scope::default()).is_err());
}

#[test]
fn a_long_text_is_cut_between_characters() {
    let long = "ã".repeat(TEXT_LIMIT);
    let payload = Payload::of_text(&long);
    assert_eq!(payload.size, long.len());
    assert!(payload.text.len() < TEXT_LIMIT + 20);
}
