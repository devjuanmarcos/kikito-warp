//! Tools that drive the Kikito built-in browser (WebView2) through the Chrome DevTools Protocol.
//!
//! Kikito starts its browser with a DevTools endpoint bound to 127.0.0.1 on an ephemeral port and
//! Chromium records that port in `DevToolsActivePort` inside the browser profile. The endpoint can
//! also be given explicitly (`endpoint` argument or `KIKITO_BROWSER_CDP`), which lets the same
//! tools drive any Chromium started with `--remote-debugging-port`.

mod capture;
mod fields;
mod keys;
mod schemas;
mod watch;

use std::fs;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub(crate) use capture::screenshot;
pub(crate) use fields::{type_text, upload};
use reqwest::Url;
pub(crate) use schemas::*;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::tools::{ToolResult, flag, required_string, string_arg, truncate_output};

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

/// The page the agent last worked on, so later calls without `target_id` stay on it. Kept after
/// that page is gone: falling back to the visible page then would act on one of the user's.
static CURRENT_TARGET: Mutex<Option<String>> = Mutex::new(None);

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
    /// How to answer JavaScript dialogs the agent's own action opens; `None` leaves them to the user.
    accept_dialogs: Option<bool>,
    dialogs: Vec<Value>,
    /// The process that draws the page is gone; only the browser still answers.
    crashed: bool,
    /// The page had crashed and was reloaded in this session.
    recovered: bool,
    /// The file picker the page asked for, kept from opening on the user's screen.
    file_chooser: Option<Value>,
}

/// Longest a responsive page takes to acknowledge a session.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const CRASHED: &str = "o processo da página caiu";
const RELOADED: &str = "A página tinha caído e foi recarregada. O que não estava salvo se perdeu; \
rode browser_read antes de continuar.";
/// Page-side helpers, installed on first use after each navigation.
const PAGE_SCRIPT: &str = include_str!("browser/page.js");

fn accepts_dialog(kind: &str, accept_dialogs: bool) -> bool {
    match kind {
        // Refusing would cancel the navigation or close that opened it, and an alert has one answer.
        "beforeunload" | "alert" => true,
        _ => accept_dialogs,
    }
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
            accept_dialogs: None,
            dialogs: Vec::new(),
            crashed: false,
            recovered: false,
            file_chooser: None,
        })
    }

    /// Fails fast when the page is stuck, and has its dialogs reported from then on.
    fn probe(&mut self) -> Result<(), String> {
        // Reports at once a page that has already crashed, which answers nothing else.
        let _ = self.call_within("Inspector.enable", json!({}), PROBE_TIMEOUT);
        if self.crashed {
            return Err(CRASHED.to_owned());
        }
        self.call_within("Page.enable", json!({}), PROBE_TIMEOUT)
            .map(|_| ())
            .map_err(|error| {
                if error.contains("tempo esgotado") {
                    "a página não responde: há um diálogo aberto nela (alert, confirm) ou um \
                     script que não termina. Peça ao usuário para fechar o diálogo, ou feche a \
                     aba com browser_close e abra outra."
                        .to_owned()
                } else {
                    error
                }
            })
    }

    /// Reloads a crashed page, which starts a new process for it.
    fn recover(&mut self) -> Result<(), String> {
        self.crashed = false;
        self.recovered = true;
        let failed = |error: String| {
            format!(
                "a página caiu e não voltou ao recarregar ({error}). Feche-a com browser_close e \
                 abra outra com browser_open."
            )
        };
        self.call_within("Page.reload", json!({}), PROBE_TIMEOUT)
            .map_err(failed)?;
        self.wait_until_loaded(DEFAULT_WAIT);
        self.call_within("Page.enable", json!({}), PROBE_TIMEOUT)
            .map(|_| ())
            .map_err(failed)
    }

    fn answer_dialog(&mut self, dialog: &Value) -> Result<(), String> {
        let Some(accept_dialogs) = self.accept_dialogs else {
            return Ok(());
        };
        let kind = dialog["type"].as_str().unwrap_or_default();
        let accept = accepts_dialog(kind, accept_dialogs);
        self.dialogs.push(json!({
            "type": kind,
            "message": dialog["message"],
            "accepted": accept,
        }));
        self.next_id += 1;
        let answer = json!({
            "id": self.next_id,
            "method": "Page.handleJavaScriptDialog",
            "params": { "accept": accept },
        });
        self.socket
            .send(Message::text(answer.to_string()))
            .map_err(|err| format!("Page.handleJavaScriptDialog: {err}"))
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
            if reply["method"] == "Page.javascriptDialogOpening" {
                self.answer_dialog(&reply["params"])?;
                continue;
            }
            if reply["method"] == "Inspector.targetCrashed" {
                self.crashed = true;
            }
            if reply["method"] == "Page.fileChooserOpened" {
                self.file_chooser = Some(reply["params"].clone());
            }
            if self.crashed && method != "Inspector.enable" {
                return Err(format!("{method}: {CRASHED}"));
            }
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
        let accept_dialogs = self.accept_dialogs;
        let dialogs = std::mem::take(&mut self.dialogs);
        *self = Self::connect(self.target.clone())?;
        self.accept_dialogs = accept_dialogs;
        self.dialogs = dialogs;
        self.probe()
    }

    /// Evaluates `expression` in the page and returns its JSON value.
    fn eval(&mut self, expression: &str) -> Result<Value, String> {
        self.eval_within(expression, COMMAND_TIMEOUT)
    }

    fn eval_within(&mut self, expression: &str, timeout: Duration) -> Result<Value, String> {
        // An expression that never yields would otherwise freeze the page for every later call.
        let script_timeout = timeout.mul_f32(0.8);
        let result = self
            .call_within(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "awaitPromise": true,
                    "returnByValue": true,
                    "userGesture": true,
                    "timeout": script_timeout.as_millis() as u64,
                }),
                timeout,
            )
            .map_err(|error| {
                // WebView2 reports the interruption as an internal error.
                if error.contains("Execution was terminated") || error.contains("Internal error") {
                    format!(
                        "o JavaScript passou de {}s sem terminar e foi interrompido",
                        script_timeout.as_secs()
                    )
                } else {
                    error
                }
            })?;
        if let Some(exception) = result.get("exceptionDetails") {
            let description = exception["exception"]["description"]
                .as_str()
                .or_else(|| exception["text"].as_str())
                .unwrap_or("exceção JavaScript");
            return Err(description.to_owned());
        }
        Ok(result["result"]["value"].clone())
    }

    /// Evaluates `expression` with the page helpers (`__kikito`) at hand. Their errors are written
    /// for the agent, so only the message is kept.
    fn run(&mut self, expression: &str) -> Result<Value, String> {
        self.eval(&with_helpers(expression))
            .map_err(|error| page_error(&error))
    }

    /// The DevTools handle of the element `expression` evaluates to.
    fn handle(&mut self, expression: &str) -> Result<Value, String> {
        let result = self.call(
            "Runtime.evaluate",
            json!({ "expression": with_helpers(expression) }),
        )?;
        match &result["result"]["objectId"] {
            Value::Null => Err("elemento não encontrado: rode browser_read de novo".to_owned()),
            handle => Ok(handle.clone()),
        }
    }

    /// The file picker opened by the last action, waiting a moment for it.
    fn wait_file_chooser(&mut self) -> Option<Value> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.file_chooser.is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
            // Any reply also delivers the events that came before it.
            self.eval("0").ok()?;
        }
        self.file_chooser.take()
    }

    fn wait_until_loaded(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        // A navigation replaces the document, so early evaluations may fail or see the old one.
        thread::sleep(Duration::from_millis(200));
        while Instant::now() < deadline && !self.crashed {
            if let Ok(state) = self.eval_within("document.readyState", time_left(deadline))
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
        let mut page = json!({
            "target_id": self.target.id,
            "url": info["url"],
            "title": info["title"],
        });
        if !self.dialogs.is_empty() {
            page["dialogs"] = json!(self.dialogs);
        }
        if self.recovered {
            page["note"] = json!(RELOADED);
        }
        page
    }
}

fn with_helpers(expression: &str) -> String {
    format!("{PAGE_SCRIPT}\n({expression})")
}

/// The message of a JavaScript error, without its name and stack.
fn page_error(error: &str) -> String {
    let message = error.split("\n    at ").next().unwrap_or(error);
    message
        .strip_prefix("Error: ")
        .unwrap_or(message)
        .to_owned()
}

/// Time until `deadline`, at most [`COMMAND_TIMEOUT`]; never zero, which sockets reject.
fn time_left(deadline: Instant) -> Duration {
    deadline
        .saturating_duration_since(Instant::now())
        .clamp(Duration::from_millis(1), COMMAND_TIMEOUT)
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

fn truncate_chars(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// The page named by `target_id` or the last one used; `None` when the agent has used none yet.
fn choose_page<'a>(
    pages: &'a [PageTarget],
    target_id: Option<&str>,
    remembered: Option<&str>,
) -> Result<Option<&'a PageTarget>, String> {
    let Some(wanted) = target_id.or(remembered) else {
        return Ok(None);
    };
    if let Some(page) = pages.iter().find(|page| page.id == wanted) {
        return Ok(Some(page));
    }
    Err(if target_id.is_some() {
        format!("página {wanted} não encontrada. Veja browser_status.")
    } else {
        format!(
            "a página em que você trabalhava ({wanted}) não existe mais: foi fechada, ou o Kikito \
             a liberou depois de um tempo oculta. Abra-a de novo com browser_open, ou escolha \
             outra com target_id (veja browser_status)."
        )
    })
}

/// A session for tools that act on the page: its dialogs are answered, its file pickers are kept
/// from opening, and it takes input as if it had the focus.
fn acting_session(arguments: &Value) -> Result<Session, String> {
    let mut session = find_session(arguments)?;
    if let Err(error) = session.probe() {
        if !session.crashed {
            return Err(error);
        }
        session.recover()?;
        return Err(RELOADED.to_owned());
    }
    session.accept_dialogs = Some(flag(arguments, "accept_dialogs"));
    // Input to a page without the focus is dropped, and its window may well be behind another.
    for method in [
        "Emulation.setFocusEmulationEnabled",
        "Page.setInterceptFileChooserDialog",
    ] {
        let _ = session.call(method, json!({ "enabled": true }));
    }
    Ok(session)
}

/// A session for tools that look at the page or replace it, which go on after a crash.
fn session(arguments: &Value) -> Result<Session, String> {
    let mut session = find_session(arguments)?;
    if let Err(error) = session.probe() {
        if !session.crashed {
            return Err(error);
        }
        session.recover()?;
    }
    Ok(session)
}

/// Whether the tools drive a Chromium other than Kikito's.
fn is_external(arguments: &Value) -> bool {
    string_arg(arguments, "endpoint").is_some()
        || std::env::var(ENDPOINT_ENV).is_ok_and(|value| !value.is_empty())
}

/// Connects to the page named by `target_id`, the last page used, or the visible page.
fn find_session(arguments: &Value) -> Result<Session, String> {
    let endpoint = resolve_endpoint(arguments)?;
    let pages = list_pages(&endpoint)?;
    if pages.is_empty() {
        return Err(
            "O navegador do Kikito não tem nenhuma página aberta. Use browser_open.".to_owned(),
        );
    }
    let page = choose_page(
        &pages,
        string_arg(arguments, "target_id"),
        remembered().as_deref(),
    )?;
    if let Some(page) = page {
        remember(&page.id);
        watch::watch(page);
        return Session::connect(page.clone());
    }
    let mut fallback = None;
    for page in pages {
        let mut session = Session::connect(page)?;
        if session.eval("document.visibilityState").ok() == Some(json!("visible")) {
            remember(&session.target.id);
            watch::watch(&session.target);
            return Ok(session);
        }
        fallback.get_or_insert(session);
    }
    let session = fallback.ok_or(NOT_AVAILABLE)?;
    remember(&session.target.id);
    watch::watch(&session.target);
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

fn has_element(arguments: &Value) -> bool {
    arguments["ref"].is_i64() || string_arg(arguments, "selector").is_some()
}

/// JavaScript expression, for [`Session::run`], of the element named by `ref` or `selector`.
fn target_expression(arguments: &Value) -> Result<String, String> {
    match (arguments["ref"].as_i64(), string_arg(arguments, "selector")) {
        (Some(reference), _) => Ok(format!("__kikito.find({reference}, null)")),
        (None, Some(selector)) => Ok(format!("__kikito.find(null, {})", js_string(selector))),
        (None, None) => Err("informe ref (de browser_read) ou selector".to_owned()),
    }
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

/// Whether `query` names a local file. Kikito's address bar would send it to the search engine.
pub(crate) fn is_local_file(query: &str) -> bool {
    let query = query.trim();
    let bytes = query.as_bytes();
    let drive_path = bytes.len() > 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive_path
        || query.starts_with(r"\\")
        || query
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
}

/// The page opened for `query` among the `new` ones, which may include tabs restored with the
/// browser or opened by someone else. `None` when no page, or more than one, matches.
fn opened_page<'a>(new: &'a [PageTarget], query: &str) -> Option<&'a PageTarget> {
    let query = query.trim();
    let wanted = Url::parse(&normalize_url(query)).ok();
    let same_site = |page: &Url| {
        wanted.as_ref().is_some_and(|wanted| {
            wanted.host_str().is_some()
                && page.host_str() == wanted.host_str()
                && page.port() == wanted.port()
        })
    };
    let same_page = |page: &Url| {
        same_site(page)
            && wanted.as_ref().is_some_and(|wanted| {
                page.path() == wanted.path() && page.query() == wanted.query()
            })
    };
    let search_results = |page: &Url| page.query_pairs().any(|(_, value)| value == query);
    let matching = |matches: &dyn Fn(&Url) -> bool| -> Vec<&'a PageTarget> {
        new.iter()
            .filter(|page| Url::parse(&page.url).is_ok_and(|url| matches(&url)))
            .collect()
    };
    let mut candidates = matching(&|page| same_page(page) || search_results(page));
    if candidates.is_empty() {
        // The site may have redirected already.
        candidates = matching(&same_site);
    }
    match candidates.as_slice() {
        [page] => Some(*page),
        _ => None,
    }
}

/// Kikito brings the tab it opens to the front, which tells it from restored ones.
fn only_visible(pages: &[PageTarget]) -> Option<&PageTarget> {
    let mut visible = pages.iter().filter(|page| {
        Session::connect((*page).clone()).is_ok_and(|mut session| {
            session.probe().is_ok()
                && session.eval("document.visibilityState").ok() == Some(json!("visible"))
        })
    });
    let page = visible.next()?;
    visible.next().is_none().then_some(page)
}

/// How long the only new page may show another address before it is taken as the opened one.
const REDIRECT_WAIT: Duration = Duration::from_secs(2);
/// The same when the browser was just started, which also brings back tabs of the last run.
const RESTORE_WAIT: Duration = Duration::from_secs(5);

pub(crate) fn open(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    if is_local_file(url) {
        return Err(
            "o navegador do Kikito não abre arquivos locais por aqui. Sirva a pasta por HTTP (por \
             exemplo em http://localhost:8000) e abra esse endereço."
                .to_owned(),
        );
    }
    let known: Option<Vec<String>> = resolve_endpoint(&json!({}))
        .and_then(|endpoint| list_pages(&endpoint))
        .map(|pages| pages.into_iter().map(|page| page.id).collect())
        .ok();
    let settle = if known.is_some() {
        REDIRECT_WAIT
    } else {
        RESTORE_WAIT
    };
    let before = known.unwrap_or_default();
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
    let mut first_seen = None;
    let mut new = Vec::new();
    while Instant::now() < deadline {
        thread::sleep(Duration::from_millis(400));
        let Ok(endpoint) = resolve_endpoint(&json!({})) else {
            continue;
        };
        let Ok(pages) = list_pages(&endpoint) else {
            continue;
        };
        new = pages;
        new.retain(|page| !before.contains(&page.id));
        if new.is_empty() {
            continue;
        }
        let first_seen = *first_seen.get_or_insert_with(Instant::now);
        let page = opened_page(&new, url).or_else(|| {
            if first_seen.elapsed() < settle {
                return None;
            }
            match new.as_slice() {
                [page] => Some(page),
                pages => only_visible(pages),
            }
        });
        if let Some(page) = page.cloned() {
            watch::watch(&page);
            remember(&page.id);
            let mut session = Session::connect(page)?;
            session.wait_until_loaded(DEFAULT_WAIT);
            return pretty(&session.page_info());
        }
    }
    if new.is_empty() {
        return Err(
            "O Kikito abriu o navegador, mas a página não apareceu no DevTools a tempo. Rode \
             browser_status em instantes."
                .to_owned(),
        );
    }
    let candidates: Vec<String> = new
        .iter()
        .map(|page| format!("- {} — {} ({})", page.id, page.title, page.url))
        .collect();
    Err(format!(
        "O Kikito abriu a aba, mas mais de uma página nova apareceu e não dá para saber qual é a \
         sua. Escolha uma e passe target_id nas próximas chamadas:\n{}",
        candidates.join("\n")
    ))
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

/// Goes back (`-1`) or forward (`1`) in the history of the page.
fn step_history(session: &mut Session, step: i64) -> Result<(), String> {
    let history = session.call("Page.getNavigationHistory", json!({}))?;
    let index = history["currentIndex"].as_i64().unwrap_or_default() + step;
    let entry = usize::try_from(index)
        .ok()
        .and_then(|index| history["entries"].get(index))
        .ok_or(if step < 0 {
            "não há página anterior no histórico desta aba"
        } else {
            "não há página seguinte no histórico desta aba"
        })?;
    session
        .call(
            "Page.navigateToHistoryEntry",
            json!({ "entryId": entry["id"] }),
        )
        .map(|_| ())
}

fn navigation_hint(error: &str) -> &'static str {
    if error.contains("CONNECTION_REFUSED") {
        ". Nada responde nesse endereço: o servidor está no ar? Veja ambientes_status"
    } else if error.contains("NAME_NOT_RESOLVED") {
        ". Esse domínio não existe ou a máquina está sem internet"
    } else if error.contains("ABORTED") {
        ". O endereço pode ser um download, ou a página cancelou a navegação"
    } else {
        ""
    }
}

pub(crate) fn navigate(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let mut session = session(arguments)?;
    session.accept_dialogs = Some(false);
    match url {
        "back" => step_history(&mut session, -1)?,
        "forward" => step_history(&mut session, 1)?,
        "reload" => {
            if !session.recovered {
                session.call("Page.reload", json!({}))?;
            }
        }
        url => {
            let url = normalize_url(url);
            let result = session.call("Page.navigate", json!({ "url": url }))?;
            if let Some(error) = result["errorText"].as_str() {
                return Err(format!(
                    "falha ao navegar para {url}: {error}{}",
                    navigation_hint(error)
                ));
            }
        }
    }
    session.wait_until_loaded(DEFAULT_WAIT);
    pretty(&session.page_info())
}

pub(crate) fn read(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    let scope = match string_arg(arguments, "selector") {
        Some(_) => target_expression(arguments)?,
        None => "null".to_owned(),
    };
    let offset = arguments["offset"].as_u64().unwrap_or_default();
    let query = js_string(string_arg(arguments, "query").unwrap_or_default());
    let mut page = session.run(&format!(
        "__kikito.read({{ offset: {offset}, query: {query}, scope: {scope}, \
         maxText: {MAX_PAGE_TEXT}, maxElements: {MAX_ELEMENTS} }})"
    ))?;
    page["target_id"] = json!(session.target.id);
    if session.recovered {
        page["note"] = json!(RELOADED);
    }
    pretty(&page)
}

/// Longest wait for an element to exist, have a size and stop moving before it is used.
const ELEMENT_WAIT: Duration = Duration::from_secs(5);

/// What the mouse does at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    Click,
    Double,
    Right,
    Hover,
}

fn gesture_at(session: &mut Session, x: f64, y: f64, gesture: Gesture) -> Result<(), String> {
    let dispatch = |session: &mut Session, kind: &str, button: &str, count: u32| {
        session
            .call(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": count }),
            )
            .map(|_| ())
    };
    // A page that just navigated can drop the DevTools connection under the first input event.
    dispatch(session, "mouseMoved", "none", 0).or_else(|error| {
        if session.crashed {
            return Err(error);
        }
        session.reconnect()?;
        dispatch(session, "mouseMoved", "none", 0)
    })?;
    let (button, counts): (&str, &[u32]) = match gesture {
        Gesture::Click => ("left", &[1]),
        Gesture::Double => ("left", &[1, 2]),
        Gesture::Right => ("right", &[1]),
        Gesture::Hover => return Ok(()),
    };
    // From here on the page may have received the click, so sending it again could submit twice.
    counts
        .iter()
        .flat_map(|count| [("mousePressed", *count), ("mouseReleased", *count)])
        .try_for_each(|(kind, count)| dispatch(session, kind, button, count))
        .map_err(|error| {
            format!(
                "o clique foi enviado, mas a página não confirmou ({error}). Ela pode ter navegado \
                 ou aberto um diálogo; confira com browser_read antes de clicar de novo."
            )
        })
}

/// Where an element sits on screen, in CSS pixels.
struct ElementPlace {
    x: f64,
    y: f64,
    /// Left, top, width and height.
    area: (f64, f64, f64, f64),
    /// Width and height of the visible part of the page.
    view: (f64, f64),
    /// What is in front of the element and would take the click.
    cover: Option<String>,
    name: String,
    kind: String,
    disabled: bool,
}

impl ElementPlace {
    fn parse(point: &Value) -> Option<Self> {
        let number = |value: &Value| value.as_f64();
        let text = |value: &Value| value.as_str().map(str::to_owned);
        Some(Self {
            x: number(&point["x"])?,
            y: number(&point["y"])?,
            area: (
                number(&point["left"])?,
                number(&point["top"])?,
                number(&point["w"])?,
                number(&point["h"])?,
            ),
            view: (number(&point["view"]["w"])?, number(&point["view"]["h"])?),
            cover: text(&point["cover"]),
            name: text(&point["name"]).unwrap_or_default(),
            kind: text(&point["kind"]).unwrap_or_default(),
            disabled: point["disabled"] == true,
        })
    }
}

/// Whether waiting cannot make the element of `expression` appear: a number read before, or a
/// selector that is not valid.
fn is_final(expression: &str, error: &str) -> bool {
    is_script_error(error) || !expression.starts_with("__kikito.find(null")
}

/// Waits until the element of `expression` exists.
fn await_element(session: &mut Session, expression: &str) -> Result<(), String> {
    let deadline = Instant::now() + ELEMENT_WAIT;
    loop {
        match session.run(&format!("!!{expression}")) {
            Ok(_) => return Ok(()),
            Err(error)
                if session.crashed || is_final(expression, &error) || Instant::now() > deadline =>
            {
                return Err(error);
            }
            Err(_) => thread::sleep(Duration::from_millis(120)),
        }
    }
}

/// Scrolls the element into view and waits until it exists, has a size and holds still.
fn locate_element(session: &mut Session, element: &str) -> Result<ElementPlace, String> {
    await_element(session, element)?;
    let deadline = Instant::now() + ELEMENT_WAIT;
    let mut previous: Option<Value> = None;
    loop {
        let point = session.run(&format!("__kikito.point({element})"))?;
        let sized =
            point["w"].as_f64().unwrap_or(0.) > 0. && point["h"].as_f64().unwrap_or(0.) > 0.;
        let still = previous
            .as_ref()
            .is_some_and(|previous| previous["x"] == point["x"] && previous["y"] == point["y"]);
        if sized && (still || Instant::now() > deadline) {
            return ElementPlace::parse(&point)
                .ok_or_else(|| "não foi possível localizar o elemento na tela".to_owned());
        }
        if Instant::now() > deadline {
            return Err(format!(
                "o elemento {} existe, mas está escondido na página",
                point["name"].as_str().unwrap_or_default()
            ));
        }
        previous = Some(point);
        thread::sleep(Duration::from_millis(120));
    }
}

pub(crate) fn click(arguments: &Value) -> ToolResult {
    let gesture = match string_arg(arguments, "action") {
        None | Some("click") => Gesture::Click,
        Some("double") => Gesture::Double,
        Some("right") => Gesture::Right,
        Some("hover") => Gesture::Hover,
        Some(other) => return Err(format!("action inválido: {other}")),
    };
    let point = match (
        has_element(arguments),
        arguments["x"].as_f64(),
        arguments["y"].as_f64(),
    ) {
        (true, None, None) => None,
        (false, Some(x), Some(y)) => Some((x, y)),
        (_, _, _) => {
            return Err(
                "informe onde clicar: ref (de browser_read), ou selector, ou x e y juntos"
                    .to_owned(),
            );
        }
    };
    let mut session = acting_session(arguments)?;
    let mut clicked = None;
    let mut note = None;
    if let Some((x, y)) = point {
        gesture_at(&mut session, x, y, gesture)?;
    } else {
        let element = target_expression(arguments)?;
        let place = locate_element(&mut session, &element)?;
        let name = &place.name;
        if gesture == Gesture::Click {
            match place.kind.as_str() {
                "select" => {
                    return Err(format!(
                        "{name} é uma lista: escolha com browser_type, passando em text o nome da \
                         opção"
                    ));
                }
                "file" => {
                    return Err(format!(
                        "{name} é um campo de arquivo: use browser_upload com o caminho do arquivo"
                    ));
                }
                _ => {}
            }
        }
        if place.disabled && gesture != Gesture::Hover {
            return Err(format!(
                "{name} está desativado na página. Preencha o que falta ou espere com browser_wait."
            ));
        }
        match (&place.cover, gesture) {
            (None, _) => gesture_at(&mut session, place.x, place.y, gesture)?,
            (Some(cover), Gesture::Click) => {
                session.run(&format!("__kikito.click({element})"))?;
                note = Some(format!(
                    "{cover} estava na frente, então o clique foi feito por JavaScript. Se nada \
                     mudou, feche o que está na frente e clique de novo."
                ));
            }
            (Some(cover), Gesture::Double | Gesture::Right | Gesture::Hover) => {
                return Err(format!(
                    "{cover} está na frente de {name}. Feche ou role a página e tente de novo."
                ));
            }
        }
        clicked = Some(place.name);
    }
    if gesture != Gesture::Hover {
        session.wait_until_loaded(Duration::from_secs(5));
    }
    let mut info = session.page_info();
    if let Some(clicked) = clicked {
        info["clicked"] = json!(clicked);
    }
    if session.file_chooser.is_some() {
        note = Some(
            "O clique pediu a escolha de um arquivo, que não foi aberta. Use browser_upload com \
             este mesmo elemento e o caminho do arquivo."
                .to_owned(),
        );
    }
    if let Some(note) = note {
        info["note"] = json!(note);
    }
    pretty(&info)
}

fn press_key(session: &mut Session, key: &str) -> Result<(), String> {
    for event in keys::parse(key)?.events() {
        session.call("Input.dispatchKeyEvent", event)?;
    }
    Ok(())
}

pub(crate) fn press(arguments: &Value) -> ToolResult {
    let name = arguments["key"]
        .as_str()
        .filter(|key| !key.is_empty())
        .ok_or("parâmetro obrigatório ausente: key")?;
    let key = keys::parse(name)?;
    let mut session = acting_session(arguments)?;
    if has_element(arguments) {
        let element = target_expression(arguments)?;
        await_element(&mut session, &element)?;
        session.run(&format!("({element}).focus()"))?;
    }
    let reach = session.run(&format!("__kikito.expectKey({})", key.is_modifier()))?;
    press_key(&mut session, name)?;
    let received = received_key(&mut session)?;
    if key.key == "Enter" || matches!(received, Received::PageChanged) {
        session.wait_until_loaded(Duration::from_secs(5));
    }
    let mut info = session.page_info();
    match received {
        Received::By(target) => info["received_by"] = json!(target),
        Received::PageChanged => info["received_by"] = json!("página anterior, que já navegou"),
        Received::Nobody if reach == "frame" => {
            info["note"] = json!(
                "O foco está em um quadro de outro site, então não dá para confirmar se a tecla \
                 chegou. Confira com browser_screenshot."
            );
        }
        Received::Nobody => {
            return Err(format!(
                "a página não confirmou a tecla {name}. Clique no elemento que deve recebê-la, ou \
                 passe ref, e confira com browser_read antes de repetir."
            ));
        }
    }
    pretty(&info)
}

enum Received {
    By(String),
    /// The key made the page navigate, so nothing is left of the one that took it.
    PageChanged,
    Nobody,
}

/// Which element took the key announced by `expectKey`.
fn received_key(session: &mut Session) -> Result<Received, String> {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let key = session.eval("window.__kikito === undefined ? 'gone' : window.__kikito.key")?;
        if key == "gone" {
            return Ok(Received::PageChanged);
        }
        if let Some(target) = key["target"].as_str() {
            return Ok(Received::By(target.to_owned()));
        }
        if Instant::now() > deadline {
            return Ok(Received::Nobody);
        }
        thread::sleep(Duration::from_millis(100));
    }
}

pub(crate) fn eval(arguments: &Value) -> ToolResult {
    let expression = required_string(arguments, "expression")?;
    let mut session = acting_session(arguments)?;
    let value = session.eval(expression)?;
    let output = match value {
        Value::String(text) => truncate_output(text),
        other => pretty(&other)?,
    };
    if session.dialogs.is_empty() {
        return Ok(output);
    }
    Ok(format!(
        "{output}\n\nDiálogos abertos pela página: {}",
        json!(session.dialogs)
    ))
}

pub(crate) fn console(arguments: &Value) -> ToolResult {
    let started = Instant::now();
    let session = session(arguments)?;
    watch::settle(started);
    let only_errors = flag(arguments, "only_errors");
    let entries: Vec<Value> = watch::watcher(&session.target.id)
        .map(|watcher| watcher.console(flag(arguments, "clear")))
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| !only_errors || watch::is_error(entry))
        .collect();
    let mut report = json!({
        "target_id": session.target.id,
        "url": session.target.url,
        "entries": entries,
    });
    if entries.is_empty() {
        report["note"] = json!(if only_errors {
            "Nenhum erro no console desde que a página carregou."
        } else {
            "Nada no console desde que a página carregou."
        });
    }
    if session.recovered {
        report["note"] = json!(RELOADED);
    }
    pretty(&report)
}

/// Requests made before the page was watched, which leave only their timing.
const NETWORK_SCRIPT: &str = r#"(() => {
  const entry = (e, type) => {
    const item = { url: e.name, type, status: e.responseStatus || undefined, ms: Math.round(e.duration) };
    if (e.transferSize) item.bytes = e.transferSize;
    return item;
  };
  return performance.getEntriesByType('navigation').map(e => entry(e, 'document'))
    .concat(performance.getEntriesByType('resource').map(e => entry(e, e.initiatorType)));
})()"#;

const MAX_LISTED_REQUESTS: usize = 100;

pub(crate) fn network(arguments: &Value) -> ToolResult {
    let mut session = session(arguments)?;
    let watcher = watch::watcher(&session.target.id);
    if let Some(id) = string_arg(arguments, "id") {
        let watcher = watcher.ok_or("a página não está sendo acompanhada; rode browser_read")?;
        return pretty(&watcher.details(id)?);
    }
    let seen = watcher
        .map(|watcher| watcher.requests())
        .unwrap_or_default();
    let before = session.eval(NETWORK_SCRIPT)?;
    let earlier = before
        .as_array()
        .into_iter()
        .flatten()
        .filter(|entry| {
            !seen
                .iter()
                .any(|request| entry["url"] == request.url.as_str())
        })
        .cloned();
    let filter = string_arg(arguments, "filter")
        .unwrap_or_default()
        .to_lowercase();
    let only_failed = flag(arguments, "only_failed");
    let mut requests: Vec<Value> = earlier
        .chain(seen.iter().map(watch::Request::summary))
        .filter(|entry| !only_failed || watch::failed(entry))
        .filter(|entry| {
            ["url", "method", "type"].iter().any(|field| {
                entry[field]
                    .as_str()
                    .is_some_and(|value| value.to_lowercase().contains(&filter))
            })
        })
        .collect();
    let total = requests.len();
    requests.drain(..total.saturating_sub(MAX_LISTED_REQUESTS));
    let mut report = json!({ "total": total, "requests": requests });
    if total > MAX_LISTED_REQUESTS {
        report["note"] = json!(format!(
            "Só as {MAX_LISTED_REQUESTS} mais recentes. Use filter para ver as outras."
        ));
    } else if total == 0 {
        report["note"] = json!("Nenhuma requisição com esse filtro.");
    }
    if session.recovered {
        report["note"] = json!(RELOADED);
    }
    pretty(&report)
}

/// Whether an evaluation failed because of the condition itself rather than a page in transition.
pub(crate) fn is_script_error(error: &str) -> bool {
    error.contains("SyntaxError") || error.contains("is not a valid selector")
}

pub(crate) fn close(arguments: &Value) -> ToolResult {
    let endpoint = resolve_endpoint(arguments)?;
    let mut session = find_session(arguments)?;
    let target = session.target.id.clone();
    if is_external(arguments) || session.probe().is_err() {
        // A standalone Chromium owns its targets, and a stuck page cannot close itself.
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
            return Ok(format!("Aba {target} fechada."));
        }
    }
    Err(format!(
        "A aba {target} não fechou. Esta versão do Kikito pode não atender ao pedido de \
         fechamento da página; atualize o Kikito ou feche a aba manualmente."
    ))
}

const MAX_WAIT: Duration = Duration::from_secs(600);

pub(crate) fn wait_timeout(arguments: &Value) -> Duration {
    arguments
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .map(Duration::from_secs)
        .unwrap_or(DEFAULT_WAIT)
        .min(MAX_WAIT)
}

/// The JavaScript condition to wait for, and how to name it in an error.
fn wait_condition(arguments: &Value) -> (String, String) {
    let mut conditions = Vec::new();
    let mut names = Vec::new();
    if let Some(text) = string_arg(arguments, "text") {
        conditions.push(format!("__kikito.includes({})", js_string(text)));
        names.push(format!("o texto \"{text}\""));
    }
    if let Some(selector) = string_arg(arguments, "selector") {
        conditions.push(format!("__kikito.exists({})", js_string(selector)));
        names.push(format!("o seletor {selector}"));
    }
    if let Some(url) = string_arg(arguments, "url") {
        conditions.push(format!("location.href.includes({})", js_string(url)));
        names.push(format!("o endereço com \"{url}\""));
    }
    if conditions.is_empty() {
        return (
            "document.readyState === 'complete'".to_owned(),
            "a página não terminou de carregar".to_owned(),
        );
    }
    let names = names.join(" e ");
    if flag(arguments, "gone") {
        (
            format!("!({})", conditions.join(" || ")),
            format!("{names} não sumiu"),
        )
    } else {
        (conditions.join(" && "), format!("{names} não apareceu"))
    }
}

pub(crate) fn wait(arguments: &Value) -> ToolResult {
    let timeout = wait_timeout(arguments);
    let (condition, failure) = wait_condition(arguments);
    let condition = with_helpers(&condition);
    let mut session = session(arguments)?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match session.eval_within(&condition, time_left(deadline)) {
            Ok(Value::Bool(true)) => return pretty(&session.page_info()),
            Err(error) if is_script_error(&error) => {
                return Err(format!("condição inválida: {}", page_error(&error)));
            }
            Err(_) if session.crashed => session.recover()?,
            Ok(_) | Err(_) => {}
        }
        thread::sleep(Duration::from_millis(250));
    }
    let info = session.page_info();
    Err(format!(
        "{failure} em {}s. A página está em {} ({}). Veja o que ela mostra com browser_read ou \
         browser_screenshot.",
        timeout.as_secs(),
        info["url"].as_str().unwrap_or("endereço desconhecido"),
        info["title"].as_str().unwrap_or_default(),
    ))
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
