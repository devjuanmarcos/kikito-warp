//! Records the console and the requests of the pages the agent works on.

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Map, Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message};

use super::{PageTarget, screen, truncate_chars};

const MAX_CONSOLE_ENTRIES: usize = 1000;
const MAX_REQUESTS: usize = 500;
const MAX_BODY: usize = 20_000;
/// How often the watcher looks for a pending question while the page is silent.
const IDLE: Duration = Duration::from_millis(250);
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

/// A command to run on the watcher's own connection: the browser only gives a response body to
/// the connection that saw the response.
struct Question {
    method: String,
    params: Value,
    answer: Sender<Result<Value, String>>,
}

#[derive(Default)]
struct Record {
    console: VecDeque<Value>,
    requests: VecDeque<Request>,
}

#[derive(Clone)]
pub(crate) struct Watcher {
    record: Arc<Mutex<Record>>,
    questions: Arc<Mutex<Sender<Question>>>,
}

/// Watchers keyed by target id.
static WATCHERS: LazyLock<Mutex<HashMap<String, Watcher>>> = LazyLock::new(Mutex::default);

/// Keeps a DevTools connection open to `page`. Enabling the domains replays what the page logged
/// before, so console entries from its load are kept even when the watcher starts later; requests
/// are only seen from then on.
///
/// Only for pages the agent works on: sites treat a page with a debugger attached as automated, so
/// watching the user's own tabs would lock them out.
pub(crate) fn watch(page: &PageTarget) {
    let Ok(mut watchers) = WATCHERS.lock() else {
        return;
    };
    if watchers.contains_key(&page.id) {
        return;
    }
    let (sender, questions) = channel();
    let watcher = Watcher {
        record: Arc::default(),
        questions: Arc::new(Mutex::new(sender)),
    };
    watchers.insert(page.id.clone(), watcher.clone());
    drop(watchers);
    let page = page.clone();
    thread::spawn(move || {
        // The page closed or the connection dropped; the next tool call starts a new watcher.
        let _ = record(&page, &watcher.record, &questions);
        if let Ok(mut watchers) = WATCHERS.lock() {
            watchers.remove(&page.id);
        }
    });
}

pub(crate) fn watcher(target: &str) -> Option<Watcher> {
    WATCHERS.lock().ok()?.get(target).cloned()
}

fn record(
    page: &PageTarget,
    record: &Mutex<Record>,
    questions: &Receiver<Question>,
) -> Result<(), String> {
    let (mut socket, _) =
        tungstenite::connect(page.ws_url.as_str()).map_err(|err| err.to_string())?;
    // Kikito's browser is the user's, so only the pages an agent drives are declared automated.
    let commands = [
        (
            "Emulation.setAutomationOverride",
            json!({ "enabled": true }),
        ),
        ("Inspector.enable", json!({})),
        ("Runtime.enable", json!({})),
        ("Log.enable", json!({})),
        ("Network.enable", json!({})),
    ]
    .into_iter()
    .chain(screen::commands(&page.id));
    let mut next_id = 0;
    for (method, params) in commands {
        next_id += 1;
        socket
            .send(Message::text(
                json!({ "id": next_id, "method": method, "params": params }).to_string(),
            ))
            .map_err(|err| err.to_string())?;
    }
    if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
        stream
            .set_read_timeout(Some(IDLE))
            .map_err(|err| err.to_string())?;
    }
    let mut pending: HashMap<u64, Sender<Result<Value, String>>> = HashMap::new();
    loop {
        while let Ok(question) = questions.try_recv() {
            next_id += 1;
            pending.insert(next_id, question.answer);
            socket
                .send(Message::text(
                    json!({ "id": next_id, "method": question.method, "params": question.params })
                        .to_string(),
                ))
                .map_err(|err| err.to_string())?;
        }
        let text = match socket.read() {
            Ok(Message::Text(text)) => text,
            Ok(_) => continue,
            Err(Error::Io(err))
                if matches!(err.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) =>
            {
                continue;
            }
            Err(err) => return Err(err.to_string()),
        };
        let Ok(event) = serde_json::from_str::<Value>(text.as_str()) else {
            continue;
        };
        if let Some(answer) = event["id"].as_u64().and_then(|id| pending.remove(&id)) {
            let result = match event["error"]["message"].as_str() {
                Some(error) => Err(error.to_owned()),
                None => Ok(event["result"].clone()),
            };
            let _ = answer.send(result);
            continue;
        }
        let Ok(mut record) = record.lock() else {
            return Ok(());
        };
        if let Some(entry) = console_entry(&event) {
            record.console.push_back(entry);
            if record.console.len() > MAX_CONSOLE_ENTRIES {
                record.console.pop_front();
            }
        } else {
            note_request(&mut record.requests, &event);
        }
    }
}

impl Watcher {
    pub(crate) fn console(&self, clear: bool) -> Vec<Value> {
        let Ok(mut record) = self.record.lock() else {
            return Vec::new();
        };
        let entries = record.console.iter().cloned().collect();
        if clear {
            record.console.clear();
        }
        entries
    }

    pub(crate) fn requests(&self) -> Vec<Request> {
        self.record
            .lock()
            .map(|record| record.requests.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Runs a command on the watcher's own connection, so what it sets lasts as long as the watcher.
    pub(crate) fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        let (answer, answered) = channel();
        self.questions
            .lock()
            .map_err(|err| err.to_string())?
            .send(Question {
                method: method.to_owned(),
                params,
                answer,
            })
            .map_err(|_| "a página foi fechada".to_owned())?;
        answered
            .recv_timeout(ANSWER_TIMEOUT)
            .map_err(|_| "a página não respondeu".to_owned())?
    }

    /// Headers, sent data and response of one request.
    pub(crate) fn details(&self, id: &str) -> Result<Value, String> {
        let request = self
            .requests()
            .into_iter()
            .find(|request| request.id == id)
            .ok_or_else(|| {
                format!(
                    "requisição {id} não encontrada. Rode browser_network sem id e use um dos ids \
                     da lista."
                )
            })?;
        let mut details = request.summary();
        details["request_headers"] = masked_headers(&request.request_headers);
        details["response_headers"] = masked_headers(&request.response_headers);
        let sent = match request.sent {
            Some(sent) => Some(sent),
            None if request.has_sent => self
                .ask("Network.getRequestPostData", json!({ "requestId": id }))
                .ok()
                .and_then(|answer| answer["postData"].as_str().map(str::to_owned)),
            None => None,
        };
        if let Some(sent) = sent {
            details["request_body"] = json!(truncate_chars(&masked_body(&sent), MAX_BODY));
        }
        details["response_body"] =
            match self.ask("Network.getResponseBody", json!({ "requestId": id })) {
                Ok(answer) => json!(match body_text(&answer) {
                    Some(text) => truncate_chars(&text, MAX_BODY),
                    None => "(conteúdo binário)".to_owned(),
                }),
                Err(error) => json!(format!(
                    "(corpo indisponível: {error}. O navegador só guarda o que a página leu; para \
                     ver o resto, repita a chamada com fetch em browser_eval.)"
                )),
            };
        Ok(details)
    }
}

#[derive(Clone, Default)]
pub(crate) struct Request {
    id: String,
    method: String,
    pub(crate) url: String,
    kind: String,
    status: Option<u64>,
    error: Option<String>,
    started: f64,
    milliseconds: Option<u64>,
    bytes: Option<u64>,
    request_headers: Value,
    response_headers: Value,
    sent: Option<String>,
    has_sent: bool,
}

impl Request {
    pub(crate) fn summary(&self) -> Value {
        let mut summary = json!({
            "id": self.id,
            "method": self.method,
            "url": truncate_chars(&self.url, 500),
            "type": self.kind,
        });
        let answered = [
            ("status", self.status),
            ("ms", self.milliseconds),
            ("bytes", self.bytes),
        ];
        for (name, value) in answered {
            if let Some(value) = value {
                summary[name] = json!(value);
            }
        }
        match &self.error {
            Some(error) => summary["error"] = json!(error),
            None if self.status.is_none() => summary["pending"] = json!(true),
            None => {}
        }
        summary
    }

    fn receive(&mut self, response: &Value) {
        self.status = response["status"].as_u64();
        self.response_headers = response["headers"].clone();
    }
}

pub(crate) fn note_request(requests: &mut VecDeque<Request>, event: &Value) {
    let params = &event["params"];
    let (Some(method), Some(id)) = (event["method"].as_str(), params["requestId"].as_str()) else {
        return;
    };
    let time = params["timestamp"].as_f64().unwrap_or_default();
    let known = requests.iter_mut().rev().find(|request| request.id == id);
    match (method, known) {
        ("Network.requestWillBeSent", known) => {
            // A redirect sends the new request under the id of the one it answers.
            if let Some(known) = known {
                known.receive(&params["redirectResponse"]);
                known.milliseconds = Some(elapsed(known.started, time));
                known.id = format!("{id}/redirect");
            }
            let request = &params["request"];
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            requests.push_back(Request {
                id: id.to_owned(),
                method: text(&request["method"]),
                url: text(&request["url"]),
                kind: text(&params["type"]).to_lowercase(),
                started: time,
                request_headers: request["headers"].clone(),
                sent: request["postData"].as_str().map(str::to_owned),
                has_sent: request["hasPostData"] == true,
                ..Request::default()
            });
            if requests.len() > MAX_REQUESTS {
                requests.pop_front();
            }
        }
        ("Network.responseReceived", Some(known)) => known.receive(&params["response"]),
        ("Network.loadingFinished", Some(known)) => {
            known.milliseconds = Some(elapsed(known.started, time));
            known.bytes = params["encodedDataLength"].as_f64().map(|size| size as u64);
        }
        ("Network.loadingFailed", Some(known)) => {
            known.milliseconds = Some(elapsed(known.started, time));
            let reason = params["blockedReason"]
                .as_str()
                .or_else(|| params["corsErrorStatus"]["corsError"].as_str())
                .or_else(|| params["errorText"].as_str())
                .unwrap_or("falhou");
            known.error = Some(if params["canceled"] == true {
                "cancelada pela página".to_owned()
            } else {
                reason.to_owned()
            });
        }
        (_, _) => {}
    }
}

/// The response as text. The browser encodes whatever the server did not declare as text.
fn body_text(answer: &Value) -> Option<String> {
    let body = answer["body"].as_str()?;
    if answer["base64Encoded"] != true {
        return Some(body.to_owned());
    }
    let text = String::from_utf8(BASE64.decode(body).ok()?).ok()?;
    (!text.contains('\0')).then_some(text)
}

fn elapsed(started: f64, ended: f64) -> u64 {
    ((ended - started).max(0.) * 1000.).round() as u64
}

/// Whether `summary` is of a request that failed.
pub(crate) fn failed(summary: &Value) -> bool {
    summary.get("error").is_some()
        || summary["status"]
            .as_u64()
            .is_some_and(|status| status >= 400)
}

fn is_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "authorization",
        "cookie",
        "token",
        "secret",
        "password",
        "passwd",
        "senha",
        "api-key",
        "apikey",
        "api_key",
    ]
    .iter()
    .any(|secret| name.contains(secret))
}

const HIDDEN: &str = "(oculto)";

pub(crate) fn masked_headers(headers: &Value) -> Value {
    let masked: Map<String, Value> = headers
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, value)| {
            let value = if is_secret(name) {
                json!(HIDDEN)
            } else {
                value.clone()
            };
            (name.clone(), value)
        })
        .collect();
    Value::Object(masked)
}

/// `body` with the values of password-like fields hidden, when it is JSON or a form.
pub(crate) fn masked_body(body: &str) -> String {
    fn mask(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                for (name, value) in fields {
                    if is_secret(name) {
                        *value = json!(HIDDEN);
                    } else {
                        mask(value);
                    }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(mask),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }
    if let Ok(mut value) = serde_json::from_str::<Value>(body) {
        mask(&mut value);
        return value.to_string();
    }
    if body.contains(char::is_whitespace) {
        return body.to_owned();
    }
    body.split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, _)) if is_secret(name) => format!("{name}={HIDDEN}"),
            Some(_) | None => pair.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// The console entry a DevTools event describes, if it is one.
pub(crate) fn console_entry(event: &Value) -> Option<Value> {
    let params = &event["params"];
    let (level, text, source) = match event["method"].as_str()? {
        "Runtime.consoleAPICalled" => {
            let text = params["args"]
                .as_array()?
                .iter()
                .map(|arg| match &arg["value"] {
                    Value::String(text) => text.clone(),
                    Value::Null => arg["description"]
                        .as_str()
                        .or_else(|| arg["type"].as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    value => value.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" ");
            let frame = &params["stackTrace"]["callFrames"][0];
            (
                params["type"].as_str()?.to_owned(),
                text,
                frame_source(frame),
            )
        }
        "Runtime.exceptionThrown" => {
            let details = &params["exceptionDetails"];
            let text = details["exception"]["description"]
                .as_str()
                .or_else(|| details["text"].as_str())
                .unwrap_or("exceção")
                .to_owned();
            ("exception".to_owned(), text, frame_source(details))
        }
        "Log.entryAdded" => {
            let entry = &params["entry"];
            (
                entry["level"].as_str()?.to_owned(),
                entry["text"].as_str()?.to_owned(),
                entry["url"].as_str().map(str::to_owned),
            )
        }
        "Inspector.targetCrashed" => (
            "crash".to_owned(),
            "o processo da página caiu".to_owned(),
            None,
        ),
        _ => return None,
    };
    let mut entry = json!({ "level": level, "text": truncate_chars(&text, 2000) });
    if let Some(source) = source.filter(|source| !source.is_empty()) {
        entry["source"] = json!(source);
    }
    Some(entry)
}

pub(crate) fn is_error(entry: &Value) -> bool {
    matches!(
        entry["level"].as_str(),
        Some("error" | "exception" | "assert" | "crash")
    )
}

fn frame_source(frame: &Value) -> Option<String> {
    let url = frame["url"].as_str().filter(|url| !url.is_empty())?;
    let line = frame["lineNumber"].as_u64().map_or(0, |line| line + 1);
    Some(format!("{url}:{line}"))
}

/// Gives a watcher that has just started the time to see the replayed console entries.
pub(crate) fn settle(started: Instant) {
    const REPLAY: Duration = Duration::from_millis(400);
    thread::sleep(REPLAY.saturating_sub(started.elapsed()));
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
