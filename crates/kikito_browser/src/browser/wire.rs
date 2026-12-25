//! DevTools connections that one thread reads while others write.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::Url;
use serde_json::{Value, json};
use tungstenite::client::client_with_config;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket, accept_hdr_with_config};

/// How long the other side has to finish the handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// Screenshots and traces go over the default limits.
fn unlimited() -> Option<WebSocketConfig> {
    Some(WebSocketConfig {
        max_message_size: None,
        max_frame_size: None,
        ..WebSocketConfig::default()
    })
}

/// Both halves of the connection write: the reading one answers pings. Each write carries whole
/// frames, so holding the lock for all of it keeps them from mixing.
#[derive(Clone)]
struct Wire {
    stream: Arc<TcpStream>,
    writing: Arc<Mutex<()>>,
}

impl Wire {
    fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
        Ok(Self {
            stream: Arc::new(stream),
            writing: Arc::default(),
        })
    }

    fn split(self, socket: WebSocket<Self>, role: Role) -> io::Result<(Incoming, Outgoing)> {
        self.stream.set_read_timeout(None)?;
        let outgoing = Outgoing {
            socket: Mutex::new(WebSocket::from_raw_socket(self.clone(), role, unlimited())),
            stream: self.stream,
        };
        Ok((Incoming(socket), outgoing))
    }
}

impl Read for Wire {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&*self.stream).read(buffer)
    }
}

impl Write for Wire {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        (&*self.stream).write_all(buffer)?;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.stream).flush()
    }
}

pub(super) struct Incoming(WebSocket<Wire>);

impl Incoming {
    /// The next message, or `None` once the connection ends.
    pub(super) fn next(&mut self) -> Option<String> {
        loop {
            if let Message::Text(text) = self.0.read().ok()? {
                return Some(text);
            }
        }
    }
}

/// Where commands go out.
pub(super) trait Link: Send + Sync {
    fn send(&self, text: String) -> Result<(), String>;
    fn hang_up(&self);
}

pub(super) struct Outgoing {
    socket: Mutex<WebSocket<Wire>>,
    stream: Arc<TcpStream>,
}

impl Link for Outgoing {
    fn send(&self, text: String) -> Result<(), String> {
        self.socket
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(Message::text(text))
            .map_err(|err| err.to_string())
    }

    fn hang_up(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Connects to a DevTools address of this machine.
pub(super) fn dial(address: &str) -> Result<(Incoming, Outgoing), String> {
    let failed = |error: String| format!("falha ao conectar em {address}: {error}");
    let url = Url::parse(address).map_err(|err| failed(err.to_string()))?;
    let host = url.host_str().unwrap_or("127.0.0.1");
    let port = url.port_or_known_default().unwrap_or(80);
    let stream = TcpStream::connect((host, port)).map_err(|err| failed(err.to_string()))?;
    let wire = Wire::new(stream).map_err(|err| failed(err.to_string()))?;
    let (socket, _) = client_with_config(address, wire.clone(), unlimited())
        .map_err(|err| failed(err.to_string()))?;
    wire.split(socket, Role::Client)
        .map_err(|err| failed(err.to_string()))
}

/// Accepts a client that asks for a path `admits` knows, and returns that path. Web pages can reach
/// this machine too, but they always send their origin, which scripts do not.
pub(super) fn welcome(
    stream: TcpStream,
    admits: impl Fn(&str) -> bool,
) -> Result<(Incoming, Outgoing, String), String> {
    let mut path = String::new();
    #[allow(clippy::result_large_err)]
    let admit = |request: &Request, response: Response| {
        if admits(request.uri().path()) && !request.headers().contains_key("origin") {
            path = request.uri().path().to_owned();
            return Ok(response);
        }
        let mut refusal = ErrorResponse::new(Some("endereço inválido".to_owned()));
        *refusal.status_mut() = StatusCode::FORBIDDEN;
        Err(refusal)
    };
    let wire = Wire::new(stream).map_err(|err| err.to_string())?;
    let socket =
        accept_hdr_with_config(wire.clone(), admit, unlimited()).map_err(|err| err.to_string())?;
    let (incoming, outgoing) = wire
        .split(socket, Role::Server)
        .map_err(|err| err.to_string())?;
    Ok((incoming, outgoing, path))
}

type Answer = Result<Value, String>;

pub(super) const NO_ANSWER: &str = "a página não respondeu";

struct Waiting {
    next_id: u64,
    answers: HashMap<u64, Sender<Answer>>,
}

/// Commands sent over a connection whose answers another thread reads.
pub(super) struct Commands {
    outgoing: Box<dyn Link>,
    first_id: u64,
    /// `None` once the connection ends.
    waiting: Mutex<Option<Waiting>>,
}

impl Commands {
    /// Ids below `first_id` are left for whoever shares the connection.
    pub(super) fn new(outgoing: impl Link + 'static, first_id: u64) -> Self {
        Self {
            outgoing: Box::new(outgoing),
            first_id,
            waiting: Mutex::new(Some(Waiting {
                next_id: first_id,
                answers: HashMap::new(),
            })),
        }
    }

    /// Sends a command as it is, for its answer to be handled by the reader.
    pub(super) fn forward(&self, text: String) -> Result<(), String> {
        self.outgoing.send(text)
    }

    pub(super) fn send(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
        answer: Sender<Answer>,
    ) -> Result<(), String> {
        let id = {
            let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            let waiting = waiting.as_mut().ok_or("a página foi fechada")?;
            let id = waiting.next_id;
            waiting.next_id += 1;
            waiting.answers.insert(id, answer);
            id
        };
        let mut command = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            command["sessionId"] = json!(session);
        }
        self.outgoing.send(command.to_string())
    }

    pub(super) fn ask(
        &self,
        method: &str,
        params: Value,
        session: Option<&str>,
        timeout: Duration,
    ) -> Answer {
        let (answer, answered) = channel();
        self.send(method, params, session, answer)?;
        answered
            .recv_timeout(timeout)
            .map_err(|_| NO_ANSWER.to_owned())?
    }

    /// Hands `message` to whoever asked for it. Returns whether it answers one of these commands.
    pub(super) fn settle(&self, message: &Value) -> bool {
        let Some(id) = message["id"].as_u64().filter(|id| *id >= self.first_id) else {
            return false;
        };
        let answer = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .and_then(|waiting| waiting.answers.remove(&id));
        if let Some(answer) = answer {
            let result = match message["error"]["message"].as_str() {
                Some(error) => Err(error.to_owned()),
                None => Ok(message["result"].clone()),
            };
            let _ = answer.send(result);
        }
        true
    }

    /// Fails the commands still waiting and closes the connection.
    pub(super) fn end(&self) {
        *self.waiting.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.outgoing.hang_up();
    }
}
