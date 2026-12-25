//! WebSocket conversations, with the login and the cookies of the environment.

use std::time::Duration;

use futures::channel::mpsc::{self, Sender, UnboundedReceiver};
use futures::future::{Either, join, select};
use futures::{SinkExt, StreamExt};
use websocket::{Message, WebSocket, WebsocketMessage, connect_error_http_response};

use crate::http::PreparedRequest;
use crate::model::{ApiRequest, BodyKind, RequestAuth};
use crate::session::Session;
use crate::variables::Scope;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// Longer texts are cut here: a conversation keeps many of them in the memory.
const TEXT_LIMIT: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Opened {
        /// Values that must not be shown, see `session::Sent`.
        hidden: Vec<String>,
    },
    Sent(Payload),
    Received(Payload),
    /// The conversation ended, with the reason.
    Closed(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    pub text: String,
    /// Bytes on the wire, also when `text` was cut.
    pub size: usize,
}

impl Payload {
    fn of_text(text: &str) -> Self {
        let mut end = text.len().min(TEXT_LIMIT);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut shown = text[..end].to_owned();
        if end < text.len() {
            shown.push_str("\n… (cortado)");
        }
        Self {
            text: shown,
            size: text.len(),
        }
    }

    fn of_bytes(bytes: &[u8]) -> Self {
        Self {
            text: format!("(binário, {} bytes)", bytes.len()),
            size: bytes.len(),
        }
    }
}

/// The message written in the body of `request`.
pub fn message(request: &ApiRequest, scope: &Scope) -> Result<String, String> {
    let text = match request.body.kind {
        BodyKind::Json | BodyKind::Text => scope.substitute(&request.body.content).text,
        BodyKind::None | BodyKind::Form | BodyKind::Graphql => String::new(),
    };
    if text.trim().is_empty() {
        return Err("Escreva a mensagem, em JSON ou texto.".to_owned());
    }
    Ok(text)
}

/// Connects to the address of `prepared`, sends what comes from `outgoing` and tells everything
/// to `events`, until one of the sides closes: `outgoing` ending closes the connection.
pub async fn converse(
    session: Session,
    auth: RequestAuth,
    scope: Scope,
    prepared: PreparedRequest,
    outgoing: UnboundedReceiver<String>,
    mut events: Sender<Event>,
) {
    async_compat::Compat::new(async move {
        let last = match session.authorize(&auth, &scope, prepared).await {
            Ok((prepared, hidden)) => talk(prepared, hidden, outgoing, &mut events).await,
            Err(error) => Event::Failed(error),
        };
        // Whoever was listening may be gone.
        let _ = events.send(last).await;
    })
    .await
}

/// Sends `messages`, waits for `wanted` answers and hangs up, all of it within `timeout`.
pub async fn exchange(
    session: Session,
    auth: RequestAuth,
    scope: Scope,
    prepared: PreparedRequest,
    messages: Vec<String>,
    wanted: usize,
    timeout: Duration,
) -> Vec<Event> {
    let total = messages.len();
    let (sender, outgoing) = mpsc::unbounded();
    for message in messages {
        // The receiver is right here.
        let _ = sender.unbounded_send(message);
    }
    let (events, mut happened) = mpsc::channel(8);
    let conversation = converse(session, auth, scope, prepared, outgoing, events);
    let mut heard = Vec::new();
    let mut line = Some(sender);
    let listening = async {
        let (mut sent, mut received) = (0, 0);
        while let Some(event) = happened.next().await {
            match &event {
                Event::Sent(_) => sent += 1,
                Event::Received(_) => received += 1,
                Event::Opened { .. } | Event::Closed(_) | Event::Failed(_) => {}
            }
            heard.push(event);
            if sent == total && received >= wanted {
                drop(line.take());
            }
        }
    };
    let whole = async_compat::Compat::new(async {
        tokio::time::timeout(timeout, join(conversation, listening)).await
    });
    if whole.await.is_err() {
        heard.push(Event::Closed(format!(
            "Parou de esperar depois de {} s.",
            timeout.as_secs()
        )));
    }
    heard
}

/// Returns the event that ends the conversation.
async fn talk(
    prepared: PreparedRequest,
    hidden: Vec<String>,
    mut outgoing: UnboundedReceiver<String>,
    events: &mut Sender<Event>,
) -> Event {
    let headers = prepared
        .headers
        .iter()
        .filter(|(name, _)| !belongs_to_handshake(name))
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect();
    let connecting = WebSocket::connect_with_headers(&prepared.url, None, headers);
    let socket = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(Ok(socket)) => socket,
        Ok(Err(error)) => return Event::Failed(describe(&error)),
        Err(_) => {
            return Event::Failed(format!(
                "Tempo esgotado: sem conexão em {} s.",
                CONNECT_TIMEOUT.as_secs()
            ));
        }
    };
    let (mut sink, mut stream) = socket.split().await;
    let mut news = Some(Event::Opened { hidden });
    let mut farewell = None;
    loop {
        if let Some(event) = news.take()
            && events.send(event).await.is_err()
        {
            return Event::Closed("Ninguém mais ouvia a conexão.".to_owned());
        }
        match select(outgoing.next(), stream.next()).await {
            Either::Left((Some(text), _)) => {
                let payload = Payload::of_text(&text);
                if let Err(error) = sink.send(Message::new(text)).await {
                    return Event::Failed(format!("A mensagem não foi enviada: {error}"));
                }
                news = Some(Event::Sent(payload));
            }
            Either::Left((None, _)) => {
                let _ = tokio::time::timeout(CLOSE_TIMEOUT, sink.close()).await;
                return Event::Closed("Conexão encerrada por você.".to_owned());
            }
            Either::Right((Some(Ok(message)), _)) => {
                if let Some(text) = message.text() {
                    news = Some(Event::Received(Payload::of_text(text)));
                } else if let Some(bytes) = message.binary() {
                    news = Some(Event::Received(Payload::of_bytes(bytes)));
                } else if let Some((code, reason)) = message.close_reason() {
                    farewell = Some(format!("O servidor encerrou a conexão ({code}). {reason}"));
                }
            }
            Either::Right((Some(Err(error)), _)) => {
                return match farewell {
                    Some(farewell) => Event::Closed(farewell),
                    None => Event::Failed(format!("A conexão caiu: {error}")),
                };
            }
            Either::Right((None, _)) => {
                let usual = || "O servidor encerrou a conexão.".to_owned();
                return Event::Closed(farewell.unwrap_or_else(usual));
            }
        }
    }
}

/// Headers the connection writes by itself.
fn belongs_to_handshake(name: &str) -> bool {
    [
        "connection",
        "upgrade",
        "content-length",
        "content-type",
        "sec-websocket-key",
        "sec-websocket-version",
        "sec-websocket-extensions",
    ]
    .iter()
    .any(|own| own.eq_ignore_ascii_case(name))
}

fn describe(error: &anyhow::Error) -> String {
    match connect_error_http_response(error) {
        Some(response) => format!(
            "O servidor recusou a conexão WebSocket: {}.",
            response.status()
        ),
        None => format!("Não foi possível conectar: {error:#}"),
    }
}

#[cfg(test)]
#[path = "ws_tests.rs"]
mod tests;
