//! Tools that drive the Kikito built-in browser (WebView2) through the Chrome DevTools Protocol.
//!
//! Kikito starts its browser with a DevTools endpoint bound to 127.0.0.1 on an ephemeral port and
//! Chromium records that port in `DevToolsActivePort` inside the browser profile. The endpoint can
//! also be given explicitly (`endpoint` argument or `KIKITO_BROWSER_CDP`), which lets the same
//! tools drive any Chromium started with `--remote-debugging-port`.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::tools::{Content, RichResult, ToolResult, required_string, string_arg, truncate_output};

const ENDPOINT_ENV: &str = "KIKITO_BROWSER_CDP";
const PORT_FILE: &str = "DevToolsActivePort";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_WAIT: Duration = Duration::from_secs(15);
const MAX_PAGE_TEXT: usize = 20_000;
const MAX_ELEMENTS: usize = 300;

const NOT_AVAILABLE: &str = "O navegador do Kikito não está acessível. Abra o navegador do projeto \
no Kikito (ou use browser_open com uma URL, que abre o painel) e tente de novo. Se o Kikito for \
uma versão antiga, sem porta DevTools, atualize-o. Também é possível apontar para outro Chromium \
com o argumento endpoint (ex.: http://127.0.0.1:9222) ou a variável KIKITO_BROWSER_CDP.";

/// The page the agent last worked on, so later calls without `target_id` stay on it.
static CURRENT_TARGET: Mutex<Option<String>> = Mutex::new(None);

fn endpoint_property() -> Value {
    json!({
        "type": "string",
        "description": "Endpoint DevTools opcional (ex.: http://127.0.0.1:9222). Padrão: o \
                        navegador do Kikito.",
    })
}

fn target_property() -> Value {
    json!({
        "type": "string",
        "description": "Página alvo (id de browser_status). Padrão: a última usada ou a visível.",
    })
}

fn element_properties() -> serde_json::Map<String, Value> {
    let mut properties = serde_json::Map::new();
    properties.insert(
        "ref".into(),
        json!({ "type": "integer", "description": "Número do elemento devolvido por browser_read." }),
    );
    properties.insert(
        "selector".into(),
        json!({ "type": "string", "description": "Seletor CSS, alternativa a ref." }),
    );
    properties.insert("target_id".into(), target_property());
    properties.insert("endpoint".into(), endpoint_property());
    properties
}

pub(crate) fn status_schema() -> Value {
    json!({ "type": "object", "properties": { "endpoint": endpoint_property() } })
}

pub(crate) fn page_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "target_id": target_property(), "endpoint": endpoint_property() },
    })
}

pub(crate) fn open_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "url": { "type": "string", "description": "URL ou termo de busca." },
            "instance_id": crate::kikito::instance_property(),
        },
        "required": ["url"],
    })
}

pub(crate) fn navigate_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "url": {
                "type": "string",
                "description": "URL de destino, ou back, forward, reload.",
            },
            "target_id": target_property(),
            "endpoint": endpoint_property(),
        },
        "required": ["url"],
    })
}

pub(crate) fn read_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target_id": target_property(),
            "endpoint": endpoint_property(),
            "selector": { "type": "string", "description": "Lê só o texto deste elemento." },
        },
    })
}

pub(crate) fn click_schema() -> Value {
    let mut properties = element_properties();
    properties.insert(
        "x".into(),
        json!({ "type": "number", "description": "Coordenada X na viewport (sem ref/selector)." }),
    );
    properties.insert("y".into(), json!({ "type": "number" }));
    json!({ "type": "object", "properties": properties })
}

pub(crate) fn type_schema() -> Value {
    let mut properties = element_properties();
    properties.insert("text".into(), json!({ "type": "string" }));
    properties.insert(
        "clear".into(),
        json!({ "type": "boolean", "description": "Apaga o valor atual antes (padrão: true)." }),
    );
    properties.insert(
        "submit".into(),
        json!({ "type": "boolean", "description": "Pressiona Enter no fim." }),
    );
    json!({ "type": "object", "properties": properties, "required": ["text"] })
}

pub(crate) fn press_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "key": {
                "type": "string",
                "description": "Enter, Tab, Escape, Backspace, Delete, ArrowUp, ArrowDown, \
                                ArrowLeft, ArrowRight, Home, End, PageUp, PageDown ou um caractere.",
            },
            "target_id": target_property(),
            "endpoint": endpoint_property(),
        },
        "required": ["key"],
    })
}

pub(crate) fn eval_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "expression": {
                "type": "string",
                "description": "Expressão JavaScript; promessas são aguardadas e o valor volta \
                                como JSON.",
            },
            "target_id": target_property(),
            "endpoint": endpoint_property(),
        },
        "required": ["expression"],
    })
}

pub(crate) fn console_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target_id": target_property(),
            "endpoint": endpoint_property(),
            "clear": { "type": "boolean", "description": "Limpa o registro depois de ler." },
        },
    })
}

pub(crate) fn screenshot_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "target_id": target_property(),
            "endpoint": endpoint_property(),
            "full_page": { "type": "boolean", "description": "Captura a página inteira (rola e junta as partes)." },
        },
    })
}

pub(crate) fn wait_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": { "type": "string", "description": "Espera este texto aparecer." },
            "selector": { "type": "string", "description": "Espera este seletor existir." },
            "timeout_secs": { "type": "integer", "description": "Padrão: 15." },
            "target_id": target_property(),
            "endpoint": endpoint_property(),
        },
    })
}

// --- Endpoint discovery ---------------------------------------------------------------------

/// `DevToolsActivePort` files of every Kikito browser profile, newest first.
fn port_files() -> Vec<PathBuf> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let Ok(channels) = fs::read_dir(local.join("warp")) else {
        return Vec::new();
    };
    let mut files: Vec<(SystemTime, PathBuf)> = channels
        .filter_map(Result::ok)
        .flat_map(|channel| {
            let profile = channel.path().join("data").join("browser").join("profile");
            [
                profile.join("EBWebView").join(PORT_FILE),
                profile.join(PORT_FILE),
            ]
        })
        .filter_map(|path| {
            let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
            Some((modified, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, path)| path).collect()
}

pub(crate) fn parse_port_file(contents: &str) -> Option<u16> {
    contents
        .lines()
        .next()?
        .trim()
        .parse()
        .ok()
        .filter(|port| *port != 0)
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .no_proxy()
        .build()
        .map_err(|err| err.to_string())
}

fn get_json(client: &reqwest::blocking::Client, url: &str) -> Result<Value, String> {
    client
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|err| err.to_string())?
        .json()
        .map_err(|err| err.to_string())
}

/// Returns the first live DevTools HTTP endpoint, e.g. `http://127.0.0.1:53412`.
fn resolve_endpoint(arguments: &Value) -> Result<String, String> {
    let client = http_client()?;
    let explicit = string_arg(arguments, "endpoint")
        .map(str::to_owned)
        .or_else(|| std::env::var(ENDPOINT_ENV).ok().filter(|v| !v.is_empty()));
    if let Some(endpoint) = explicit {
        let endpoint = endpoint.trim_end_matches('/').to_owned();
        get_json(&client, &format!("{endpoint}/json/version"))
            .map_err(|err| format!("endpoint {endpoint} não respondeu: {err}"))?;
        return Ok(endpoint);
    }
    for file in port_files() {
        let Some(port) = fs::read_to_string(&file)
            .ok()
            .as_deref()
            .and_then(parse_port_file)
        else {
            continue;
        };
        let endpoint = format!("http://127.0.0.1:{port}");
        if get_json(&client, &format!("{endpoint}/json/version")).is_ok() {
            return Ok(endpoint);
        }
    }
    Err(NOT_AVAILABLE.to_owned())
}

#[derive(Clone, Debug)]
struct PageTarget {
    id: String,
    title: String,
    url: String,
    ws_url: String,
}

fn list_pages(endpoint: &str) -> Result<Vec<PageTarget>, String> {
    let client = http_client()?;
    let targets = get_json(&client, &format!("{endpoint}/json/list"))?;
    Ok(targets
        .as_array()
        .into_iter()
        .flatten()
        .filter(|target| target["type"] == "page")
        .filter_map(|target| {
            Some(PageTarget {
                id: target["id"].as_str()?.to_owned(),
                title: target["title"].as_str().unwrap_or_default().to_owned(),
                url: target["url"].as_str().unwrap_or_default().to_owned(),
                ws_url: target["webSocketDebuggerUrl"].as_str()?.to_owned(),
            })
        })
        .collect())
}

// --- CDP session ----------------------------------------------------------------------------

struct Session {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
    target: PageTarget,
}

impl Session {
    fn connect(target: PageTarget) -> Result<Self, String> {
        let (socket, _) = tungstenite::connect(target.ws_url.as_str())
            .map_err(|err| format!("falha ao conectar na página {}: {err}", target.id))?;
        if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
            stream
                .set_read_timeout(Some(COMMAND_TIMEOUT))
                .map_err(|err| err.to_string())?;
        }
        Ok(Self {
            socket,
            next_id: 0,
            target,
        })
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.call_within(method, params, COMMAND_TIMEOUT)
    }

    fn call_within(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        if let MaybeTlsStream::Plain(stream) = self.socket.get_ref() {
            stream
                .set_read_timeout(Some(timeout))
                .map_err(|err| err.to_string())?;
        }
        self.next_id += 1;
        let id = self.next_id;
        let request = json!({ "id": id, "method": method, "params": params });
        self.socket
            .send(Message::text(request.to_string()))
            .map_err(|err| format!("{method}: {err}"))?;
        let deadline = Instant::now() + timeout;
        loop {
            if Instant::now() > deadline {
                return Err(format!("{method}: tempo esgotado ({}s)", timeout.as_secs()));
            }
            let message = self.socket.read().map_err(|err| match err {
                tungstenite::Error::Io(io)
                    if io.kind() == std::io::ErrorKind::TimedOut
                        || io.kind() == std::io::ErrorKind::WouldBlock =>
                {
                    format!("{method}: tempo esgotado ({}s)", timeout.as_secs())
                }
                err => format!("{method}: {err}"),
            })?;
            let Message::Text(text) = message else {
                continue;
            };
            let Ok(reply) = serde_json::from_str::<Value>(text.as_str()) else {
                continue;
            };
            if reply["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Err(format!(
                    "{method}: {}",
                    error["message"].as_str().unwrap_or("erro do DevTools")
                ));
            }
            return Ok(reply["result"].clone());
        }
    }

    /// Opens a fresh connection to the same page, after the previous one dropped.
    fn reconnect(&mut self) -> Result<(), String> {
        *self = Self::connect(self.target.clone())?;
        Ok(())
    }

    /// Evaluates `expression` in the page and returns its JSON value.
    fn eval(&mut self, expression: &str) -> Result<Value, String> {
        let result = self.call(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true,
                "userGesture": true,
            }),
        )?;
        if let Some(exception) = result.get("exceptionDetails") {
            let description = exception["exception"]["description"]
                .as_str()
                .or_else(|| exception["text"].as_str())
                .unwrap_or("exceção JavaScript");
            return Err(description.to_owned());
        }
        Ok(result["result"]["value"].clone())
    }

    fn wait_until_loaded(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        // A navigation replaces the document, so early evaluations may fail or see the old one.
        thread::sleep(Duration::from_millis(200));
        while Instant::now() < deadline {
            if let Ok(state) = self.eval("document.readyState")
                && state == "complete"
            {
                return;
            }
            thread::sleep(Duration::from_millis(200));
        }
    }

    fn page_info(&mut self) -> Value {
        let info = self
            .eval("({ url: location.href, title: document.title })")
            .unwrap_or(Value::Null);
        json!({
            "target_id": self.target.id,
            "url": info["url"],
            "title": info["title"],
        })
    }
}

fn remember(target: &str) {
    if let Ok(mut current) = CURRENT_TARGET.lock() {
        *current = Some(target.to_owned());
    }
}

fn remembered() -> Option<String> {
    CURRENT_TARGET
        .lock()
        .ok()
        .and_then(|current| current.clone())
}

// --- Console watcher ------------------------------------------------------------------------

const MAX_CONSOLE_ENTRIES: usize = 1000;

type ConsoleLog = Arc<Mutex<VecDeque<Value>>>;

/// Console and error entries of the pages the agent works on, keyed by target id.
static CONSOLE: LazyLock<Mutex<HashMap<String, ConsoleLog>>> = LazyLock::new(Mutex::default);

/// Keeps a DevTools connection open to `page` that records its console messages, exceptions and
/// browser log entries. Enabling the domains replays what the page logged before, so entries from
/// its load are kept even when the watcher starts later.
///
/// Only for pages the agent works on: sites treat a page with a debugger attached as automated, so
/// watching the user's own tabs would lock them out.
fn watch_console(page: &PageTarget) {
    let log = {
        let Ok(mut watched) = CONSOLE.lock() else {
            return;
        };
        if watched.contains_key(&page.id) {
            return;
        }
        let log = ConsoleLog::default();
        watched.insert(page.id.clone(), log.clone());
        log
    };
    let page = page.clone();
    thread::spawn(move || {
        // The page closed or the connection dropped; the next tool call starts a new watcher.
        let _ = record_console(&page, &log);
        if let Ok(mut watched) = CONSOLE.lock() {
            watched.remove(&page.id);
        }
    });
}

fn record_console(page: &PageTarget, log: &ConsoleLog) -> Result<(), String> {
    let (mut socket, _) =
        tungstenite::connect(page.ws_url.as_str()).map_err(|err| err.to_string())?;
    // Kikito's browser is the user's, so only the pages an agent drives are declared automated.
    let commands = [
        (
            "Emulation.setAutomationOverride",
            json!({ "enabled": true }),
        ),
        ("Runtime.enable", json!({})),
        ("Log.enable", json!({})),
    ];
    for (index, (method, params)) in commands.into_iter().enumerate() {
        socket
            .send(Message::text(
                json!({ "id": index + 1, "method": method, "params": params }).to_string(),
            ))
            .map_err(|err| err.to_string())?;
    }
    loop {
        let Message::Text(text) = socket.read().map_err(|err| err.to_string())? else {
            continue;
        };
        let Ok(event) = serde_json::from_str::<Value>(text.as_str()) else {
            continue;
        };
        let Some(entry) = console_entry(&event) else {
            continue;
        };
        if let Ok(mut log) = log.lock() {
            log.push_back(entry);
            while log.len() > MAX_CONSOLE_ENTRIES {
                log.pop_front();
            }
        }
    }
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
        _ => return None,
    };
    let mut entry = json!({ "level": level, "text": truncate_chars(&text, 2000) });
    if let Some(source) = source.filter(|source| !source.is_empty()) {
        entry["source"] = json!(source);
    }
    Some(entry)
}

fn frame_source(frame: &Value) -> Option<String> {
    let url = frame["url"].as_str().filter(|url| !url.is_empty())?;
    let line = frame["lineNumber"].as_u64().map_or(0, |line| line + 1);
    Some(format!("{url}:{line}"))
}

fn truncate_chars(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Connects to the page named by `target_id`, the last page used, or the visible page.
fn session(arguments: &Value) -> Result<Session, String> {
    let endpoint = resolve_endpoint(arguments)?;
    let pages = list_pages(&endpoint)?;
    if pages.is_empty() {
        return Err(
            "O navegador do Kikito não tem nenhuma página aberta. Use browser_open.".to_owned(),
        );
    }
    let wanted = string_arg(arguments, "target_id")
        .map(str::to_owned)
        .or_else(remembered);
    if let Some(wanted) = wanted {
        if let Some(page) = pages.iter().find(|page| page.id == wanted) {
            remember(&page.id);
            watch_console(page);
            return Session::connect(page.clone());
        }
        if string_arg(arguments, "target_id").is_some() {
            return Err(format!(
                "página {wanted} não encontrada. Veja browser_status."
            ));
        }
    }
    let mut fallback = None;
    for page in pages {
        let mut session = Session::connect(page)?;
        if session.eval("document.visibilityState").ok() == Some(json!("visible")) {
            remember(&session.target.id);
            watch_console(&session.target);
            return Ok(session);
        }
        fallback.get_or_insert(session);
    }
    let session = fallback.ok_or(NOT_AVAILABLE)?;
    remember(&session.target.id);
    watch_console(&session.target);
    Ok(session)
}

fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value)
        .map(truncate_output)
        .map_err(|err| err.to_string())
}

fn js_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_owned())
}

/// JavaScript expression for the element named by `ref` or `selector`.
pub(crate) fn element_expression(arguments: &Value) -> Result<String, String> {
    let selector = match (
        arguments.get("ref").and_then(Value::as_u64),
        string_arg(arguments, "selector"),
    ) {
        (Some(reference), _) => format!("[data-kikito-ref=\"{reference}\"]"),
        (None, Some(selector)) => selector.to_owned(),
        (None, None) => return Err("informe ref (de browser_read) ou selector".to_owned()),
    };
    let selector = js_string(&selector);
    Ok(format!(
        "(() => {{ const el = document.querySelector({selector}); \
         if (!el) throw new Error('elemento não encontrado: ' + {selector} + \
         '. Rode browser_read de novo.'); return el; }})()"
    ))
}

// --- Tools ----------------------------------------------------------------------------------

pub(crate) fn status(arguments: &Value) -> ToolResult {
    let endpoint = resolve_endpoint(arguments)?;
    let pages = list_pages(&endpoint)?;
    let current = remembered();
    let pages: Vec<Value> = pages
        .iter()
        .map(|page| {
            json!({
                "target_id": page.id,
                "title": page.title,
                "url": page.url,
                "current": current.as_deref() == Some(page.id.as_str()),
            })
        })
        .collect();
    pretty(&json!({ "endpoint": endpoint, "pages": pages }))
}

pub(crate) fn open(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let before: Vec<String> = resolve_endpoint(&json!({}))
        .and_then(|endpoint| list_pages(&endpoint))
        .map(|pages| pages.into_iter().map(|page| page.id).collect())
        .unwrap_or_default();
    let mut action = json!({
        "action": "surface.browser.open",
        "params": { "query": url },
    });
    // Agents run inside a Kikito terminal; their tabs go to that terminal's group.
    if let Some(session) = std::env::var("WARP_TERMINAL_SESSION_UUID")
        .ok()
        .filter(|session| !session.trim().is_empty())
    {
        action["params"]["terminal_session"] = json!(session);
    }
    if let Some(instance) = string_arg(arguments, "instance_id") {
        action["instance_id"] = json!(instance);
    }
    crate::kikito::action(&action)?;
    let deadline = Instant::now() + DEFAULT_WAIT;
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(400));
        let Ok(endpoint) = resolve_endpoint(&json!({})) else {
            continue;
        };
        let Ok(pages) = list_pages(&endpoint) else {
            continue;
        };
        if let Some(page) = pages.into_iter().find(|page| !before.contains(&page.id)) {
            watch_console(&page);
            remember(&page.id);
            let mut session = Session::connect(page)?;
            session.wait_until_loaded(DEFAULT_WAIT);
            return pretty(&session.page_info());
        }
    }
    Err(
        "O Kikito abriu o navegador, mas a página não apareceu no DevTools a tempo. Rode \
         browser_status em instantes."
            .to_owned(),
    )
}

/// Schemes passed through as typed; anything else is a host, given `http://` when local.
const KEPT_SCHEMES: [&str; 8] = [
    "http:",
    "https:",
    "file:",
    "data:",
    "about:",
    "blob:",
    "view-source:",
    "javascript:",
];

pub(crate) fn normalize_url(url: &str) -> String {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if lower.contains("://") || KEPT_SCHEMES.iter().any(|scheme| lower.starts_with(scheme)) {
        return url.to_owned();
    }
    let host = lower.split(['/', ':']).next().unwrap_or_default();
    let local = matches!(host, "localhost" | "127.0.0.1" | "0.0.0.0" | "[")
        || host.ends_with(".localhost")
        || lower.starts_with("[::1]");
    if local {
        format!("http://{url}")
    } else {
        format!("https://{url}")
    }
}

pub(crate) fn navigate(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let mut session = session(arguments)?;
    match url {
        "back" => {
            session.eval("history.back()")?;
        }
        "forward" => {
            session.eval("history.forward()")?;
        }
        "reload" => {
            session.call("Page.reload", json!({}))?;
        }
        url => {
            let url = normalize_url(url);
            let result = session.call("Page.navigate", json!({ "url": url }))?;
            if let Some(error) = result["errorText"].as_str() {
                return Err(format!("falha ao navegar para {url}: {error}"));
            }
        }
    }
    session.wait_until_loaded(DEFAULT_WAIT);
    pretty(&session.page_info())
}

const READ_SCRIPT: &str = r#"(() => {
  document.querySelectorAll('[data-kikito-ref]').forEach(e => e.removeAttribute('data-kikito-ref'));
  const selectors = 'a[href],button,input,select,textarea,summary,[role=button],[role=link],' +
    '[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=option],[role=switch],' +
    '[role=textbox],[role=combobox],[contenteditable=""],[contenteditable=true],[onclick],[tabindex]';
  const out = [];
  let n = 0;
  for (const el of document.querySelectorAll(selectors)) {
    const r = el.getBoundingClientRect();
    const st = getComputedStyle(el);
    if (r.width === 0 || r.height === 0 || st.visibility === 'hidden' || st.display === 'none'
        || el.disabled || el.type === 'hidden') continue;
    n++;
    el.setAttribute('data-kikito-ref', String(n));
    const label = (el.getAttribute('aria-label') || el.innerText || el.value || el.placeholder
      || el.title || el.name || el.alt || '').trim().replace(/\s+/g, ' ').slice(0, 100);
    const item = { ref: n, tag: el.tagName.toLowerCase(), label };
    const kind = el.getAttribute('type') || el.getAttribute('role');
    if (kind) item.type = kind;
    if (el.href) item.href = el.href;
    if (el.checked) item.checked = true;
    if (!(r.bottom > 0 && r.top < innerHeight)) item.offscreen = true;
    out.push(item);
    if (n >= MAX_ELEMENTS) break;
  }
  const text = (document.body ? document.body.innerText : '').slice(0, MAX_TEXT);
  return { url: location.href, title: document.title, readyState: document.readyState,
           scroll: { y: Math.round(scrollY), height: document.documentElement.scrollHeight,
                     viewport: innerHeight }, text, elements: out };
})()"#;

pub(crate) fn read(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    if string_arg(arguments, "selector").is_some() {
        let element = element_expression(arguments)?;
        let text = session.eval(&format!("({element}).innerText"))?;
        return Ok(truncate_output(
            text.as_str().unwrap_or_default().to_owned(),
        ));
    }
    let script = READ_SCRIPT
        .replace("MAX_ELEMENTS", &MAX_ELEMENTS.to_string())
        .replace("MAX_TEXT", &MAX_PAGE_TEXT.to_string());
    let mut page = session.eval(&script)?;
    page["target_id"] = json!(session.target.id);
    pretty(&page)
}

/// Longest wait for an element to exist, have a size and stop moving before it is clicked.
const ELEMENT_WAIT: Duration = Duration::from_secs(5);

fn mouse_click(session: &mut Session, x: f64, y: f64) -> Result<(), String> {
    let dispatch = |session: &mut Session| -> Result<(), String> {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            session.call(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": "left", "clickCount": 1 }),
            )?;
        }
        Ok(())
    };
    // A page that just navigated can drop the DevTools connection under the first input event.
    dispatch(session).or_else(|_| {
        session.reconnect()?;
        dispatch(session)
    })
}

/// Where an element sits on screen, and whether a click there would reach it.
struct ElementPoint {
    x: f64,
    y: f64,
    reachable: bool,
}

/// Scrolls the element into view and waits until it exists, has a size and holds still.
fn locate_element(session: &mut Session, element: &str) -> Result<ElementPoint, String> {
    let probe = format!(
        "(() => {{ const el = {element}; \
         el.scrollIntoView({{block: 'center', inline: 'center'}}); \
         const r = el.getBoundingClientRect(); \
         const x = r.left + r.width / 2, y = r.top + r.height / 2; \
         const hit = document.elementFromPoint(x, y); \
         return {{ x, y, w: r.width, h: r.height, \
                   reachable: !!hit && (hit === el || el.contains(hit) || hit.contains(el)) }}; }})()"
    );
    let deadline = Instant::now() + ELEMENT_WAIT;
    let mut previous: Option<Value> = None;
    loop {
        match session.eval(&probe) {
            Ok(point) => {
                let sized = point["w"].as_f64().unwrap_or(0.) > 0.
                    && point["h"].as_f64().unwrap_or(0.) > 0.;
                let still = previous.as_ref().is_some_and(|previous| {
                    previous["x"] == point["x"] && previous["y"] == point["y"]
                });
                if sized && (still || Instant::now() > deadline) {
                    return match (point["x"].as_f64(), point["y"].as_f64()) {
                        (Some(x), Some(y)) => Ok(ElementPoint {
                            x,
                            y,
                            reachable: point["reachable"] == json!(true),
                        }),
                        _ => Err("não foi possível localizar o elemento na tela".to_owned()),
                    };
                }
                previous = Some(point);
            }
            Err(error) if Instant::now() > deadline => return Err(error),
            Err(_) => {}
        }
        if Instant::now() > deadline {
            return Err("o elemento não ficou visível (largura ou altura zero)".to_owned());
        }
        thread::sleep(Duration::from_millis(120));
    }
}

pub(crate) fn click(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    let method = match (
        arguments.get("x").and_then(Value::as_f64),
        arguments.get("y").and_then(Value::as_f64),
    ) {
        (Some(x), Some(y)) => {
            mouse_click(&mut session, x, y)?;
            "mouse"
        }
        _ => {
            let element = element_expression(arguments)?;
            let point = locate_element(&mut session, &element)?;
            if point.reachable {
                mouse_click(&mut session, point.x, point.y)?;
                "mouse"
            } else {
                // Something (an overlay, a sticky header) covers the element's center.
                session.eval(&format!(
                    "(() => {{ ({element}).click(); return true; }})()"
                ))?;
                "javascript (outro elemento cobria o ponto do clique)"
            }
        }
    };
    session.wait_until_loaded(Duration::from_secs(5));
    let mut info = session.page_info();
    info["click"] = json!(method);
    pretty(&info)
}

pub(crate) fn type_text(arguments: &Value) -> ToolResult {
    let text = arguments
        .get("text")
        .and_then(Value::as_str)
        .ok_or("parâmetro obrigatório ausente: text")?;
    let clear = arguments
        .get("clear")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut session = session(arguments)?;
    if arguments.get("ref").is_some() || string_arg(arguments, "selector").is_some() {
        let element = element_expression(arguments)?;
        let point = locate_element(&mut session, &element)?;
        if point.reachable {
            mouse_click(&mut session, point.x, point.y)?;
        }
        session.eval(&format!(
            "(() => {{ const el = {element}; el.focus(); \
             if ({clear} && 'value' in el) {{ el.select ? el.select() : null; }} \
             else if ({clear} && el.isContentEditable) {{ document.execCommand('selectAll'); }} \
             return true; }})()"
        ))?;
        if clear {
            press_key(&mut session, "Delete")?;
        }
    }
    session.call("Input.insertText", json!({ "text": text }))?;
    if arguments.get("submit").and_then(Value::as_bool) == Some(true) {
        press_key(&mut session, "Enter")?;
        session.wait_until_loaded(Duration::from_secs(5));
    }
    pretty(&session.page_info())
}

/// `(key, code, windowsVirtualKeyCode, text)` for named keys.
pub(crate) fn key_definition(key: &str) -> Option<(&'static str, &'static str, u32, &'static str)> {
    Some(match key {
        "Enter" => ("Enter", "Enter", 13, "\r"),
        "Tab" => ("Tab", "Tab", 9, ""),
        "Escape" => ("Escape", "Escape", 27, ""),
        "Backspace" => ("Backspace", "Backspace", 8, ""),
        "Delete" => ("Delete", "Delete", 46, ""),
        "ArrowUp" => ("ArrowUp", "ArrowUp", 38, ""),
        "ArrowDown" => ("ArrowDown", "ArrowDown", 40, ""),
        "ArrowLeft" => ("ArrowLeft", "ArrowLeft", 37, ""),
        "ArrowRight" => ("ArrowRight", "ArrowRight", 39, ""),
        "Home" => ("Home", "Home", 36, ""),
        "End" => ("End", "End", 35, ""),
        "PageUp" => ("PageUp", "PageUp", 33, ""),
        "PageDown" => ("PageDown", "PageDown", 34, ""),
        " " | "Space" => (" ", "Space", 32, " "),
        _ => return None,
    })
}

fn press_key(session: &mut Session, key: &str) -> Result<(), String> {
    if let Some((key, code, vk, text)) = key_definition(key) {
        let mut down = json!({
            "type": "keyDown",
            "key": key,
            "code": code,
            "windowsVirtualKeyCode": vk,
            "nativeVirtualKeyCode": vk,
        });
        if !text.is_empty() {
            down["text"] = json!(text);
        }
        session.call("Input.dispatchKeyEvent", down)?;
        session.call(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": key, "code": code, "windowsVirtualKeyCode": vk }),
        )?;
        return Ok(());
    }
    if key.chars().count() == 1 {
        session.call(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyDown", "key": key, "text": key }),
        )?;
        session.call(
            "Input.dispatchKeyEvent",
            json!({ "type": "keyUp", "key": key }),
        )?;
        return Ok(());
    }
    Err(format!("tecla não suportada: {key}"))
}

pub(crate) fn press(arguments: &Value) -> ToolResult {
    let key = required_string(arguments, "key")?;
    let mut session = session(arguments)?;
    press_key(&mut session, key)?;
    if key == "Enter" {
        session.wait_until_loaded(Duration::from_secs(5));
    }
    pretty(&session.page_info())
}

pub(crate) fn eval(arguments: &Value) -> ToolResult {
    let expression = required_string(arguments, "expression")?;
    let mut session = session(arguments)?;
    let value = session.eval(expression)?;
    match value {
        Value::String(text) => Ok(truncate_output(text)),
        other => pretty(&other),
    }
}

/// Tallest full-page capture, in device pixels; longer pages are scaled down to fit.
const MAX_CAPTURE_HEIGHT: u32 = 8000;
const SCREENSHOT_TIMEOUT: Duration = Duration::from_secs(10);

/// Chromium paints only the visible tab, so a capture of a hidden one never completes.
fn ensure_visible(session: &mut Session) -> Result<(), String> {
    if session.eval("document.visibilityState")? == json!("visible") {
        return Ok(());
    }
    let _ = session.call("Page.bringToFront", json!({}));
    thread::sleep(Duration::from_millis(300));
    if session.eval("document.visibilityState")? == json!("visible") {
        return Ok(());
    }
    Err(
        "a página está em uma aba de fundo do Kikito e não é desenhada, então não dá para \
         capturá-la. Peça ao usuário para trazer a aba para frente, ou abra a página com \
         browser_open (a aba nova fica visível)."
            .to_owned(),
    )
}

fn capture_viewport(session: &mut Session) -> Result<image::RgbaImage, String> {
    let result = session.call_within(
        "Page.captureScreenshot",
        json!({ "format": "png" }),
        SCREENSHOT_TIMEOUT,
    )?;
    let data = result["data"]
        .as_str()
        .ok_or("o DevTools não devolveu a imagem")?;
    let bytes = BASE64
        .decode(data)
        .map_err(|err| format!("imagem inválida: {err}"))?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map(|image| image.to_rgba8())
        .map_err(|err| format!("imagem inválida: {err}"))
}

/// Scrolls through the page one viewport at a time and stacks the captures, because
/// `captureBeyondViewport` never completes in a composited WebView2.
fn capture_full_page(session: &mut Session) -> Result<image::RgbaImage, String> {
    let metrics = session.eval(
        "({ height: innerHeight, total: Math.max(document.documentElement.scrollHeight, \
         document.body ? document.body.scrollHeight : 0), start: scrollY })",
    )?;
    let viewport = metrics["height"]
        .as_f64()
        .filter(|h| *h > 0.)
        .ok_or("viewport sem altura")?;
    let total = metrics["total"].as_f64().unwrap_or(viewport).max(viewport);
    let start = metrics["start"].as_f64().unwrap_or(0.);
    let mut canvas: Option<image::RgbaImage> = None;
    let mut scale = 1.;
    let mut offset = 0.;
    let result = (|| {
        while offset < total {
            let scrolled = session.eval(&format!("(scrollTo(0, {offset}), scrollY)"))?;
            thread::sleep(Duration::from_millis(250));
            let actual = scrolled.as_f64().unwrap_or(offset);
            let shot = capture_viewport(session)?;
            scale = f64::from(shot.height()) / viewport;
            let canvas = canvas.get_or_insert_with(|| {
                image::RgbaImage::new(shot.width(), (total * scale).ceil() as u32)
            });
            // The last viewport stops at the bottom and repeats rows already captured.
            let skip = ((offset - actual).max(0.) * scale).round() as u32;
            let top = (offset * scale).round() as i64;
            let rows = image::imageops::crop_imm(
                &shot,
                0,
                skip.min(shot.height()),
                shot.width(),
                shot.height().saturating_sub(skip),
            )
            .to_image();
            image::imageops::replace(canvas, &rows, 0, top);
            offset += viewport;
        }
        Ok::<(), String>(())
    })();
    let _ = session.eval(&format!("scrollTo(0, {start})"));
    result?;
    let canvas = canvas.ok_or("página vazia")?;
    if canvas.height() <= MAX_CAPTURE_HEIGHT {
        return Ok(canvas);
    }
    let width = (f64::from(canvas.width()) * f64::from(MAX_CAPTURE_HEIGHT)
        / f64::from(canvas.height()))
    .round() as u32;
    Ok(image::imageops::resize(
        &canvas,
        width.max(1),
        MAX_CAPTURE_HEIGHT,
        image::imageops::FilterType::Triangle,
    ))
}

pub(crate) fn screenshot(arguments: &Value) -> RichResult {
    let mut session = session(arguments)?;
    ensure_visible(&mut session)?;
    let full_page = arguments.get("full_page").and_then(Value::as_bool) == Some(true);
    let data = if full_page {
        let image = capture_full_page(&mut session)?;
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|err| format!("falha ao gerar a imagem: {err}"))?;
        BASE64.encode(png)
    } else {
        session.call_within(
            "Page.captureScreenshot",
            json!({ "format": "png" }),
            SCREENSHOT_TIMEOUT,
        )?["data"]
            .as_str()
            .ok_or("o DevTools não devolveu a imagem")?
            .to_owned()
    };
    let info = session.page_info();
    Ok(vec![
        Content::Text(format!("{} — {}", info["title"], info["url"])),
        Content::Image {
            data,
            mime: "image/png",
        },
    ])
}

pub(crate) fn console(arguments: &Value) -> ToolResult {
    let session = session(arguments)?;
    let log = CONSOLE
        .lock()
        .ok()
        .and_then(|watched| watched.get(&session.target.id).cloned());
    let clear = arguments.get("clear").and_then(Value::as_bool) == Some(true);
    let entries: Vec<Value> = match &log {
        Some(log) => {
            let mut log = log.lock().map_err(|err| err.to_string())?;
            let entries = log.iter().cloned().collect();
            if clear {
                log.clear();
            }
            entries
        }
        None => Vec::new(),
    };
    pretty(&json!({
        "target_id": session.target.id,
        "note": "Inclui mensagens, exceções e avisos do navegador desde o carregamento da página.",
        "entries": entries,
    }))
}

const NETWORK_SCRIPT: &str = r#"(() => {
  const nav = performance.getEntriesByType('navigation').map(e => ({
    url: e.name, type: 'document', status: e.responseStatus, ms: Math.round(e.duration) }));
  const res = performance.getEntriesByType('resource').slice(-200).map(e => ({
    url: e.name, type: e.initiatorType, status: e.responseStatus, ms: Math.round(e.duration),
    bytes: e.transferSize }));
  return nav.concat(res);
})()"#;

pub(crate) fn network(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    let entries = session.eval(NETWORK_SCRIPT)?;
    pretty(&json!({ "requests": entries }))
}

/// Whether an evaluation failed because of the condition itself rather than a page in transition.
pub(crate) fn is_script_error(error: &str) -> bool {
    error.contains("SyntaxError") || error.contains("is not a valid selector")
}

pub(crate) fn close(arguments: &Value) -> ToolResult {
    let endpoint = resolve_endpoint(arguments)?;
    let mut session = session(arguments)?;
    let target = session.target.id.clone();
    let external = string_arg(arguments, "endpoint").is_some()
        || std::env::var(ENDPOINT_ENV).is_ok_and(|value| !value.is_empty());
    if external {
        // A standalone Chromium owns its targets, so closing one directly is safe there.
        drop(session);
        let client = http_client()?;
        client
            .get(format!("{endpoint}/json/close/{target}"))
            .send()
            .map_err(|err| format!("falha ao fechar {target}: {err}"))?;
    } else {
        // Kikito owns its tabs: the page asks to close its window and Kikito closes the tab.
        let _ = session.eval("setTimeout(() => window.close(), 0), true");
        drop(session);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(250));
        if list_pages(&endpoint).is_ok_and(|pages| pages.iter().all(|page| page.id != target)) {
            if let Ok(mut current) = CURRENT_TARGET.lock()
                && current.as_deref() == Some(target.as_str())
            {
                *current = None;
            }
            return Ok(format!("Aba {target} fechada."));
        }
    }
    Err(format!(
        "A aba {target} não fechou. Esta versão do Kikito pode não atender ao pedido de \
         fechamento da página; atualize o Kikito ou feche a aba manualmente."
    ))
}

pub(crate) fn wait(arguments: &Value) -> ToolResult {
    let timeout = arguments
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_WAIT);
    let condition = match (
        string_arg(arguments, "text"),
        string_arg(arguments, "selector"),
    ) {
        (Some(text), _) => format!(
            "!!document.body && document.body.innerText.includes({})",
            js_string(text)
        ),
        (None, Some(selector)) => format!("!!document.querySelector({})", js_string(selector)),
        (None, None) => "document.readyState === 'complete'".to_owned(),
    };
    let mut session = session(arguments)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match session.eval(&condition) {
            Ok(Value::Bool(true)) => return pretty(&session.page_info()),
            Err(error) if is_script_error(&error) => {
                return Err(format!("condição inválida: {error}"));
            }
            _ => {}
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(format!("condição não atendida em {}s", timeout.as_secs()))
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
