//! Tools that drive the Kikito built-in browser (WebView2) through the Chrome DevTools Protocol.
//!
//! Kikito starts its browser with a DevTools endpoint bound to 127.0.0.1 on an ephemeral port and
//! Chromium records that port in `DevToolsActivePort` inside the browser profile. The endpoint can
//! also be given explicitly (`endpoint` argument or `KIKITO_BROWSER_CDP`), which lets the same
//! tools drive any Chromium started with `--remote-debugging-port`.

mod broker;
mod capture;
mod edge;
mod fields;
mod heavy;
mod idle;
mod keys;
mod pages;
mod playwright;
mod schemas;
mod screen;
mod testing;
mod watch;
mod wire;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub(crate) use broker::run as run_test_browser;
pub(crate) use capture::screenshot;
pub(crate) use fields::{type_text, upload};
pub(crate) use playwright::playwright;
use reqwest::blocking::Client;
pub(crate) use schemas::*;
pub(crate) use screen::resize;
use serde_json::{Value, json};
pub(crate) use testing::PROCESS as TEST_BROWSER;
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

/// The page the agent last opened, where calls without `target_id` go. Kept after that page is
/// gone: falling back to the visible page then would act on one of the user's.
static CURRENT_TARGET: Mutex<Option<String>> = Mutex::new(None);

thread_local! {
    /// The current page as the call on this thread sees it, whatever other calls open meanwhile.
    static CALL_TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
    /// When the call on this thread arrived, until its first action takes it.
    static ARRIVAL: Cell<Option<Instant>> = const { Cell::new(None) };
    /// When the action on this thread has to answer.
    static ACTION_DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Runs `call` with `page` as its current page.
pub(crate) fn on_page<T>(page: Option<String>, call: impl FnOnce() -> T) -> T {
    let before = CALL_TARGET.replace(page);
    let result = call();
    CALL_TARGET.set(before);
    result
}

/// The call this thread is about to run arrived at `when` and may have waited in line since.
pub(crate) fn arrived(when: Instant) {
    ARRIVAL.set(Some(when));
}

const ACTION_LIMIT: Duration = Duration::from_secs(60);
/// For actions that may wait for a place in the test browser, or take several captures.
const LONG_ACTION_LIMIT: Duration = Duration::from_secs(120);

/// How long the tool `name` has to answer. `None` for those that act through others or not at all.
fn action_limit(name: &str, arguments: &Value) -> Option<Duration> {
    match name {
        "browser_batch" | "browser_playwright" | "browser_status" => None,
        "browser_wait" => Some(wait_timeout(arguments) + COMMAND_TIMEOUT),
        "browser_open" | "browser_screenshot" | "browser_close" => Some(LONG_ACTION_LIMIT),
        name if name.starts_with("browser_") => Some(ACTION_LIMIT),
        _ => None,
    }
}

/// Runs the tool `name` with a single deadline for everything it does, counting its time in line.
pub(crate) fn limited<T>(
    name: &str,
    arguments: &Value,
    call: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let Some(limit) = action_limit(name, arguments) else {
        return call();
    };
    let now = Instant::now();
    // The agent chose how long a wait takes, and that is about the page.
    let start = ARRIVAL
        .take()
        .filter(|_| name != "browser_wait")
        .unwrap_or(now);
    let deadline = start + limit;
    if now >= deadline {
        return Err(format!(
            "{name} não começou: passou {}s na fila, atrás de outras chamadas na mesma página. \
             Nada foi feito; pode repetir.",
            limit.as_secs()
        ));
    }
    let before = ACTION_DEADLINE.replace(Some(deadline));
    let result = call();
    ACTION_DEADLINE.set(before);
    result
}

const UNKNOWN: &str = "resultado desconhecido";

/// The error of an action that was sent and may have been done.
fn unknown(error: String) -> String {
    if error.starts_with(UNKNOWN) {
        return error;
    }
    format!(
        "{UNKNOWN}: a ação foi enviada, mas a página não confirmou ({error}). Ela pode ter sido \
         feita; confira com browser_read antes de repetir."
    )
}

/// Whether repeating `method` could do something twice.
fn is_action(method: &str, params: &Value) -> bool {
    match method {
        "Input.dispatchMouseEvent" => params["type"] != "mouseMoved",
        "Input.dispatchKeyEvent"
        | "Input.insertText"
        | "DOM.setFileInputFiles"
        | "Page.navigate"
        | "Page.navigateToHistoryEntry"
        | "Page.reload" => true,
        _ => false,
    }
}

/// The highest element number given on each page.
static HIGHEST_REF: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Mutex::default);

fn highest_ref(target: &str) -> u64 {
    HIGHEST_REF
        .lock()
        .ok()
        .and_then(|highest| highest.get(target).copied())
        .unwrap_or_default()
}

fn raise_refs(target: &str, given: u64) {
    if let Ok(mut highest) = HIGHEST_REF.lock() {
        let highest = highest.entry(target.to_owned()).or_default();
        *highest = given.max(*highest);
    }
}

/// Notes the element numbers in what the page answered.
fn note_refs(target: &str, answer: &Value) {
    let given = ["elements", "elements_added", "states"]
        .into_iter()
        .filter_map(|list| answer[list].as_array())
        .flatten()
        .filter_map(|element| element["ref"].as_u64())
        .max();
    if let Some(given) = given {
        raise_refs(target, given);
    }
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

/// Building a client takes longer than any request to this machine.
static HTTP: LazyLock<Result<Client, String>> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(0)
        .no_proxy()
        .build()
        .map_err(|err| err.to_string())
});

fn http_client() -> Result<&'static Client, String> {
    HTTP.as_ref().map_err(Clone::clone)
}

fn get_json(url: &str) -> Result<Value, String> {
    http_client()?
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|err| err.to_string())?
        .json()
        .map_err(|err| err.to_string())
}

/// Returns the first live DevTools HTTP endpoint, e.g. `http://127.0.0.1:53412`.
fn resolve_endpoint(arguments: &Value) -> Result<String, String> {
    let explicit = string_arg(arguments, "endpoint")
        .map(str::to_owned)
        .or_else(|| std::env::var(ENDPOINT_ENV).ok().filter(|v| !v.is_empty()));
    if let Some(endpoint) = explicit {
        let endpoint = endpoint.trim_end_matches('/').to_owned();
        get_json(&format!("{endpoint}/json/version"))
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
        if get_json(&format!("{endpoint}/json/version")).is_ok() {
            return Ok(endpoint);
        }
    }
    Err(NOT_AVAILABLE.to_owned())
}

/// The address where Kikito's browser last answered.
static ENDPOINT: Mutex<Option<String>> = Mutex::new(None);

/// The DevTools address and the pages open there.
fn live_pages(arguments: &Value) -> Result<(String, Vec<PageTarget>), String> {
    let external = is_external(arguments);
    let known = ENDPOINT.lock().ok().and_then(|endpoint| endpoint.clone());
    if let Some(endpoint) = known.filter(|_| !external)
        && let Ok(pages) = list_pages(&endpoint)
    {
        return Ok((endpoint, pages));
    }
    let endpoint = resolve_endpoint(arguments)?;
    let pages = list_pages(&endpoint)?;
    if !external && let Ok(mut known) = ENDPOINT.lock() {
        *known = Some(endpoint.clone());
    }
    Ok((endpoint, pages))
}

#[derive(Clone, Debug)]
struct PageTarget {
    id: String,
    title: String,
    url: String,
    ws_url: String,
}

fn list_pages(endpoint: &str) -> Result<Vec<PageTarget>, String> {
    let targets = get_json(&format!("{endpoint}/json/list"))?;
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

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const INTERCEPT_FILES: &str = "Page.setInterceptFileChooserDialog";
const EMULATE_FOCUS: &str = "Emulation.setFocusEmulationEnabled";

struct Session {
    /// Present until the session ends.
    socket: Option<Socket>,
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
    /// The page started going to another document, which has not arrived yet.
    leaving: bool,
    /// Another document or address arrived since [`Session::mark`].
    arrived: bool,
    loaded: bool,
    /// Takes input as if the page had the focus, and keeps its file pickers from opening.
    acting: bool,
    /// Something was sent that must not be repeated without looking at the page.
    acted: bool,
    /// Leaves the connection for the next call.
    kept: bool,
    /// The connection dropped or still owes an answer, so it is of no use to another call.
    spent: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.kept || self.spent || self.crashed || thread::panicking() {
            return;
        }
        // Between calls the page is the user's: dialogs and file pickers have to open for them.
        let acting: &[&str] = if self.acting {
            &[INTERCEPT_FILES, EMULATE_FOCUS]
        } else {
            &[]
        };
        let rested = acting
            .iter()
            .try_for_each(|method| self.send(method, json!({ "enabled": false })).map(|_| ()))
            .and_then(|()| self.send("Page.disable", json!({})));
        if rested.is_ok()
            && let Some(socket) = self.socket.take()
        {
            idle::keep(self.target.clone(), socket, self.next_id);
        }
    }
}

/// How long after a click or key a page may still start to navigate because of it.
const NAVIGATION_START: Duration = Duration::from_millis(100);
/// Windows rounds socket timeouts up to half a second, so shorter ones are waited for here.
const SHORT_WAIT: Duration = Duration::from_secs(1);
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
        Ok(Self::over(target, socket, 0))
    }

    fn over(target: PageTarget, socket: Socket, next_id: u64) -> Self {
        Self {
            socket: Some(socket),
            next_id,
            target,
            accept_dialogs: None,
            dialogs: Vec::new(),
            crashed: false,
            recovered: false,
            file_chooser: None,
            leaving: false,
            arrived: false,
            loaded: false,
            acting: false,
            acted: false,
            kept: false,
            spent: false,
        }
    }

    /// Fails fast when the page is stuck, and has its dialogs reported from then on.
    fn probe(&mut self) -> Result<(), String> {
        // Reports at once a page that has already crashed, which answers nothing else.
        self.send("Inspector.enable", json!({}))?;
        let enabled = self.send("Page.enable", json!({}))?;
        let mut last = None;
        if self.acting {
            // Input to a page without the focus is dropped, and its window may well be behind
            // another.
            for method in [EMULATE_FOCUS, INTERCEPT_FILES] {
                last = Some((method, self.send(method, json!({ "enabled": true }))?));
            }
        }
        let answer = self.answer(enabled, "Page.enable", PROBE_TIMEOUT);
        if self.crashed {
            return Err(CRASHED.to_owned());
        }
        answer.map_err(|error| {
            if error.contains("tempo esgotado") {
                "a página não responde: há um diálogo aberto nela (alert, confirm) ou um \
                     script que não termina. Peça ao usuário para fechar o diálogo, ou feche a \
                     aba com browser_close e abra outra."
                    .to_owned()
            } else {
                error
            }
        })?;
        // Whatever came before that answer is from an earlier call.
        self.leaving = false;
        self.arrived = false;
        self.loaded = false;
        self.file_chooser = None;
        if let Some((method, id)) = last {
            let _ = self.answer(id, method, PROBE_TIMEOUT);
        }
        Ok(())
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
        // The reload was not what the agent asked for.
        self.acted = false;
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
        self.send("Page.handleJavaScriptDialog", json!({ "accept": accept }))
            .map(|_| ())
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.call_within(method, params, COMMAND_TIMEOUT)
    }

    fn stream(&self) -> Option<&TcpStream> {
        match self.socket.as_ref()?.get_ref() {
            MaybeTlsStream::Plain(stream) => Some(stream),
            _ => None,
        }
    }

    fn read_socket(&mut self, timeout: Duration) -> Result<Option<Message>, String> {
        let deadline = Instant::now() + timeout;
        let short = timeout < SHORT_WAIT;
        if let Some(stream) = self.stream() {
            stream
                .set_nonblocking(short)
                .map_err(|err| err.to_string())?;
            if !short {
                stream
                    .set_read_timeout(Some(timeout))
                    .map_err(|err| err.to_string())?;
            }
        }
        let read = loop {
            let Some(socket) = &mut self.socket else {
                break Err("a conexão terminou".to_owned());
            };
            match socket.read() {
                Ok(message) => break Ok(Some(message)),
                Err(tungstenite::Error::Io(error))
                    if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) =>
                {
                    if !short || Instant::now() >= deadline {
                        break Ok(None);
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                Err(error) => break Err(error.to_string()),
            }
        };
        if short && let Some(stream) = self.stream() {
            stream
                .set_nonblocking(false)
                .map_err(|err| err.to_string())?;
        }
        read
    }

    /// Reads the next message, keeping what it says about the page. `None` when nothing came
    /// within `timeout`.
    fn receive(&mut self, timeout: Duration) -> Result<Option<Value>, String> {
        let Some(message) = self.read_socket(timeout)? else {
            return Ok(None);
        };
        let Message::Text(text) = message else {
            return Ok(Some(Value::Null));
        };
        let message: Value = serde_json::from_str(text.as_str()).unwrap_or_default();
        let params = &message["params"];
        let on_main_frame = params["frameId"] == self.target.id.as_str();
        match message["method"].as_str() {
            Some("Page.javascriptDialogOpening") => self.answer_dialog(params)?,
            Some("Page.fileChooserOpened") => self.file_chooser = Some(params.clone()),
            Some("Inspector.targetCrashed") => self.crashed = true,
            Some("Page.frameStartedLoading") if on_main_frame => self.leaving = true,
            Some("Page.frameStoppedLoading") if on_main_frame => self.leaving = false,
            Some("Page.frameNavigated") if params["frame"]["parentId"].is_null() => {
                self.leaving = false;
                self.arrived = true;
            }
            Some("Page.navigatedWithinDocument") if on_main_frame => self.arrived = true,
            Some("Page.loadEventFired") => self.loaded = true,
            Some(_) | None => {}
        }
        Ok(Some(message))
    }

    /// Follows the page until `done`, for at most `timeout`. Returns whether it got there; an
    /// error means the connection ended.
    fn listen(&mut self, timeout: Duration, done: impl Fn(&Self) -> bool) -> Result<bool, String> {
        let deadline = Instant::now() + timeout;
        while !done(self) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || self.receive(left)?.is_none() {
                return Ok(done(self));
            }
        }
        Ok(true)
    }

    fn call_within(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let id = self.send(method, params)?;
        self.answer(id, method, timeout)
    }

    /// The error of a connection that can no longer tell what happened on the page.
    fn lost(&mut self, method: &str, error: &str) -> String {
        self.spent = true;
        let error = format!("{method}: {error}");
        if self.acted { unknown(error) } else { error }
    }

    /// Sends a command and returns the id of its answer.
    fn send(&mut self, method: &str, params: Value) -> Result<u64, String> {
        // Nothing new starts once the action is out of time.
        if ACTION_DEADLINE
            .get()
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Err(self.lost(method, "tempo esgotado para a ação"));
        }
        self.next_id += 1;
        let id = self.next_id;
        self.acted |= is_action(method, &params);
        let request = json!({ "id": id, "method": method, "params": params });
        let sent = match &mut self.socket {
            Some(socket) => socket.send(Message::text(request.to_string())),
            None => Err(tungstenite::Error::ConnectionClosed),
        };
        sent.map_err(|err| self.lost(method, &err.to_string()))?;
        Ok(id)
    }

    fn answer(&mut self, id: u64, method: &str, timeout: Duration) -> Result<Value, String> {
        let now = Instant::now();
        let deadline = ACTION_DEADLINE
            .get()
            .map_or(now + timeout, |deadline| deadline.min(now + timeout));
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let reply = if left.is_zero() {
                None
            } else {
                self.receive(left)
                    .map_err(|error| self.lost(method, &error))?
            };
            let Some(reply) = reply else {
                let waited = now.elapsed().as_secs();
                return Err(self.lost(method, &format!("tempo esgotado ({waited}s)")));
            };
            if self.crashed {
                return Err(self.lost(method, CRASHED));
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
        let file_chooser = self.file_chooser.take();
        let recovered = self.recovered;
        let (acting, acted, kept) = (self.acting, self.acted, self.kept);
        self.spent = true;
        *self = Self::connect(self.target.clone())?;
        self.acting = acting;
        self.acted = acted;
        self.kept = kept;
        self.accept_dialogs = accept_dialogs;
        self.dialogs = dialogs;
        self.recovered = recovered;
        self.probe()?;
        self.file_chooser = file_chooser;
        Ok(())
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
        // The page keeps the element for as long as the connection that asked for it lasts.
        self.kept = false;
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
        let _ = self.listen(Duration::from_secs(2), |page| page.file_chooser.is_some());
        self.file_chooser.take()
    }

    /// Waits for the navigation the last action started, if any, and for the page to load.
    fn wait_until_loaded(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        let mut followed = self.listen(NAVIGATION_START, |page| page.leaving || page.arrived);
        while Instant::now() < deadline && !self.crashed {
            if followed.is_err() && self.reconnect().is_err() {
                return;
            }
            if self.leaving {
                // Until the new document arrives, evaluations still see the old one.
                followed = self.listen(time_left(deadline), |page| !page.leaving);
                continue;
            }
            self.loaded = false;
            if let Ok(state) = self.eval_within("document.readyState", time_left(deadline))
                && state == "complete"
                && !self.leaving
            {
                return;
            }
            followed = self.listen(Duration::from_millis(100), |page| {
                page.loaded || page.leaving
            });
        }
    }

    /// Waits for a new tab, which starts empty, to begin going to its address.
    fn wait_for_address(&mut self) {
        if self.eval("location.href").ok() == Some(json!("about:blank")) {
            let _ = self.listen(Duration::from_secs(3), |page| page.leaving || page.arrived);
        }
    }

    /// Takes note of what the page shows, for [`Session::outcome`] to compare after an action.
    fn mark(&mut self) {
        self.arrived = false;
        let first = highest_ref(&self.target.id);
        let _ = self.run(&format!("__kikito.mark({first})"));
    }

    /// The page after an action, with what changed on it.
    fn outcome(&mut self) -> Value {
        let changed = self
            .eval("window.__kikito === undefined || !__kikito.before ? null : __kikito.changes()");
        let mut info = self.page_info();
        match changed {
            // The notes went away with the document they were about.
            Ok(Value::Null) => {
                info["changed"] = json!("Outra página foi carregada: leia com browser_read.");
            }
            Ok(changed) => {
                note_refs(&self.target.id, &changed);
                info["changed"] = changed;
            }
            Err(_) => {}
        }
        info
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
    CALL_TARGET.set(Some(target.to_owned()));
    if let Ok(mut current) = CURRENT_TARGET.lock() {
        *current = Some(target.to_owned());
    }
}

/// Keeps the current page current after Kikito gave its tab another page.
fn replace_current(released: &str, page: &str) {
    raise_refs(page, highest_ref(released));
    if CALL_TARGET.with_borrow(|current| current.as_deref() == Some(released)) {
        CALL_TARGET.set(Some(page.to_owned()));
    }
    if let Ok(mut current) = CURRENT_TARGET.lock()
        && current.as_deref() == Some(released)
    {
        *current = Some(page.to_owned());
    }
}

/// The current page for calls that arrive now.
pub(crate) fn current_page() -> Option<String> {
    CURRENT_TARGET
        .lock()
        .ok()
        .and_then(|current| current.clone())
}

fn remembered() -> Option<String> {
    CALL_TARGET.with_borrow(Clone::clone).or_else(current_page)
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
    wanted: Option<&str>,
) -> Result<Option<&'a PageTarget>, String> {
    let Some(wanted) = wanted else {
        return Ok(None);
    };
    pages
        .iter()
        .find(|page| page.id == wanted)
        .map(Some)
        .ok_or_else(|| {
            format!(
                "a página {wanted} não existe mais: a aba foi fechada. Abra outra com \
                 browser_open, ou escolha uma com target_id (veja browser_status)."
            )
        })
}

/// A session for tools that act on the page: its dialogs are answered, its file pickers are kept
/// from opening, and it takes input as if it had the focus.
fn acting_session(arguments: &Value) -> Result<Session, String> {
    let mut session = find_session(arguments)?;
    session.acting = true;
    if let Err(error) = session.probe() {
        if !session.crashed {
            return Err(error);
        }
        session.recover()?;
        return Err(RELOADED.to_owned());
    }
    session.accept_dialogs = Some(flag(arguments, "accept_dialogs"));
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

/// Whether `target` is in a browser other than Kikito's, whose pages have no tab to look after.
fn is_apart(arguments: &Value, target: &str) -> bool {
    is_external(arguments) || testing::page(target).is_some()
}

/// Connects to the page named by `target_id` or the last page used. Another Chromium has no other
/// users, so there the visible page also serves.
fn find_session(arguments: &Value) -> Result<Session, String> {
    let external = is_external(arguments);
    if !external
        && let Some(page) = string_arg(arguments, "target_id")
            .map(str::to_owned)
            .or_else(remembered)
            .and_then(|target| testing::page(&target))
    {
        return test_session(page);
    }
    let mut wanted = string_arg(arguments, "target_id")
        .map(str::to_owned)
        .or_else(remembered)
        .map(|target| pages::latest(&target));
    if !external
        && let Some(target) = &wanted
        && let Some(session) = idle::take(target)
    {
        pages::claim(target)?;
        watch::watch(&session.target);
        return Ok(session);
    }
    let (_, mut pages) = live_pages(arguments)?;
    if pages.is_empty() && external {
        return Err("Esse navegador não tem nenhuma página aberta.".to_owned());
    }
    let mut reloading = false;
    if !external {
        let Some(target) = &wanted else {
            return Err(
                "você ainda não abriu nenhuma página. Use browser_open. Para agir numa aba do \
                 usuário, se ele pediu, passe o target_id dela (veja browser_status)."
                    .to_owned(),
            );
        };
        if pages.iter().all(|page| page.id != *target)
            && let Some(revived) = pages::revive(target)
        {
            (_, pages) = live_pages(arguments)?;
            replace_current(target, &revived);
            wanted = Some(revived);
            reloading = true;
        }
    }
    let page = choose_page(&pages, wanted.as_deref())?;
    if let Some(page) = page {
        if !external {
            pages::claim(&page.id)?;
        }
        watch::watch(page);
        let mut session = Session::connect(page.clone())?;
        session.kept = !external;
        if reloading {
            session.wait_until_loaded(DEFAULT_WAIT);
        }
        return Ok(session);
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

fn test_session(page: PageTarget) -> Result<Session, String> {
    watch::watch(&page);
    if let Some(session) = idle::take(&page.id) {
        return Ok(session);
    }
    let target = page.id.clone();
    let mut session = Session::connect(page).map_err(|_| {
        testing::forget(&target);
        format!("a aba de teste {target} não existe mais. Abra outra com browser_open.")
    })?;
    session.kept = true;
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
    arguments["ref"].is_i64()
        || string_arg(arguments, "selector").is_some()
        || string_arg(arguments, "label").is_some()
}

/// JavaScript expression, for [`Session::run`], of the element the arguments name.
fn target_expression(arguments: &Value) -> Result<String, String> {
    if let Some(reference) = arguments["ref"].as_i64() {
        return Ok(format!("__kikito.find({reference}, null)"));
    }
    if let Some(selector) = string_arg(arguments, "selector") {
        return Ok(format!("__kikito.find(null, {})", js_string(selector)));
    }
    string_arg(arguments, "label")
        .map(|label| format!("__kikito.named({})", js_string(label)))
        .ok_or_else(|| "informe ref (de browser_read), label ou selector".to_owned())
}

// --- Tools ----------------------------------------------------------------------------------

pub(crate) fn status(arguments: &Value) -> ToolResult {
    let current = remembered();
    let opened = pages::opened();
    let tests: Vec<Value> = if is_external(arguments) {
        Vec::new()
    } else {
        testing::list()
            .into_iter()
            .map(|test| {
                json!({
                    "target_id": test.page.id,
                    "title": test.page.title,
                    "url": test.page.url,
                    "current": current.as_deref() == Some(test.page.id.as_str()),
                    "context": test.context,
                })
            })
            .collect()
    };
    let (endpoint, pages) = match live_pages(arguments) {
        Ok(live) => live,
        // The test browser does not depend on Kikito's.
        Err(_) if !tests.is_empty() => Default::default(),
        Err(error) => return Err(error),
    };
    let pages: Vec<Value> = pages
        .iter()
        .map(|page| {
            json!({
                "target_id": page.id,
                "title": page.title,
                "url": page.url,
                "current": current.as_deref() == Some(page.id.as_str()),
                "opened_by_you": opened.contains(&page.id),
            })
        })
        .collect();
    let mut report = json!({ "pages": pages });
    if !tests.is_empty() {
        report["test_pages"] = json!(tests);
    }
    // Kikito's own address reaches every tab and sign-in; scripts get theirs in browser_playwright.
    if is_external(arguments) {
        report["endpoint"] = json!(endpoint);
    }
    pretty(&report)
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

const NO_WINDOW: &str = "o navegador de testes não tem janela. Para o usuário ver a página, abra o \
endereço no Kikito, com browser_open sem test nem context.";
const LOCAL_FILE: &str = "o navegador do Kikito não abre arquivos locais por aqui. Sirva a pasta \
por HTTP (por exemplo em http://localhost:8000) e abra esse endereço.";

/// Opens `url` in the test browser and waits for it to load. Returns the page's id.
pub(crate) fn open_test_page(url: &str, context: &str) -> Result<String, String> {
    if is_local_file(url) {
        return Err(LOCAL_FILE.to_owned());
    }
    let page = testing::open(context)?;
    let _place = heavy::place();
    let target = page.id.clone();
    let loaded = test_session(page).and_then(|mut session| {
        session.probe()?;
        session.accept_dialogs = Some(false);
        go_to(&mut session, url)?;
        session.wait_until_loaded(DEFAULT_WAIT);
        let status = session
            .eval("performance.getEntriesByType('navigation')[0]?.responseStatus ?? 0")
            .ok()
            .and_then(|status| status.as_u64())
            .filter(|status| *status >= 400);
        match status {
            Some(status) => Err(format!("{url} respondeu HTTP {status}")),
            None => Ok(()),
        }
    });
    match loaded {
        Ok(()) => Ok(target),
        Err(error) => {
            let _ = testing::close(&target);
            Err(error)
        }
    }
}

pub(crate) fn close_test_page(target: &str) -> Result<(), String> {
    testing::close(target)
}

/// How many errors the page `target` logged, and the first one.
pub(crate) fn logged_errors(target: &str) -> Option<(usize, String)> {
    let errors: Vec<Value> = watch::watcher(target)?
        .console(false)
        .into_iter()
        .filter(watch::is_error)
        // Browsers ask for the icon on their own; a site without one is not broken.
        .filter(|entry| {
            !entry["source"]
                .as_str()
                .is_some_and(|source| source.contains("/favicon.ico"))
        })
        .collect();
    let first = errors.first()?;
    let text = first["text"].as_str().unwrap_or_default().to_owned();
    Some((errors.len(), text))
}

pub(crate) fn open(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let context = string_arg(arguments, "context");
    if flag(arguments, "test") || context.is_some() {
        if flag(arguments, "show") {
            return Err(NO_WINDOW.to_owned());
        }
        let target = open_test_page(url, context.unwrap_or_default())?;
        remember(&target);
        return pretty(&find_session(&json!({ "target_id": target }))?.page_info());
    }
    if is_local_file(url) {
        return Err(LOCAL_FILE.to_owned());
    }
    let _place = heavy::place();
    let target = pages::open(url, &arguments["instance_id"])?;
    remember(&target);
    if flag(arguments, "show") {
        pages::show(&target)?;
    }
    let mut session = session(&json!({ "target_id": target }))
        .map_err(|error| format!("a aba {target} abriu, mas {error}"))?;
    if url.trim() != "about:blank" {
        session.wait_for_address();
    }
    session.wait_until_loaded(DEFAULT_WAIT);
    pretty(&session.page_info())
}

pub(crate) fn show(arguments: &Value) -> ToolResult {
    let mut session = find_session(arguments)?;
    if testing::page(&session.target.id).is_some() {
        return Err(NO_WINDOW.to_owned());
    }
    if is_external(arguments) {
        session.call("Page.bringToFront", json!({}))?;
    } else {
        pages::show(&session.target.id)?;
    }
    pretty(&session.page_info())
}

/// Commands that reach past the agent's own page, such as the sign-ins of the whole browser, or
/// leave it waiting for an answer nobody gives.
fn is_blocked_command(method: &str) -> bool {
    ["Browser.", "Target.", "Fetch.", "Debugger.", "Storage."]
        .iter()
        .any(|domain| method.starts_with(domain))
        || [
            "Page.close",
            "Page.crash",
            "Page.setInterceptFileChooserDialog",
            "Network.getCookies",
            "Network.getAllCookies",
            "Network.setCookie",
            "Network.setCookies",
            "Network.deleteCookies",
            "Network.clearBrowserCookies",
            "Network.clearBrowserCache",
        ]
        .contains(&method)
}

pub(crate) fn cdp(arguments: &Value) -> ToolResult {
    let method = required_string(arguments, "method")?;
    if is_blocked_command(method) {
        return Err(format!(
            "{method} não é aceito: alcança outras abas ou os logins do usuário, ou deixa a página \
             parada. Para abas, use browser_open e browser_close; para dados da própria página, \
             browser_eval."
        ));
    }
    let params = match &arguments["params"] {
        Value::Null => json!({}),
        params => params.clone(),
    };
    let session = session(arguments)?;
    let watcher = watch::watcher(&session.target.id)
        .ok_or("a página acabou de fechar; abra outra com browser_open")?;
    pretty(&watcher.ask(method, params).map_err(|error| {
        if error == wire::NO_ANSWER {
            unknown(error)
        } else {
            error
        }
    })?)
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

fn go_to(session: &mut Session, url: &str) -> Result<(), String> {
    let url = normalize_url(url);
    let result = session.call("Page.navigate", json!({ "url": url }))?;
    match result["errorText"].as_str() {
        Some(error) => Err(format!(
            "falha ao navegar para {url}: {error}{}",
            navigation_hint(error)
        )),
        None => Ok(()),
    }
}

pub(crate) fn navigate(arguments: &Value) -> ToolResult {
    let url = required_string(arguments, "url")?;
    let mut session = session(arguments)?;
    session.accept_dialogs = Some(false);
    session.arrived = false;
    let _place = heavy::place();
    match url {
        "back" => step_history(&mut session, -1)?,
        "forward" => step_history(&mut session, 1)?,
        "reload" => {
            if !session.recovered {
                session.call("Page.reload", json!({}))?;
            }
        }
        url => go_to(&mut session, url)?,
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
    let first = highest_ref(&session.target.id);
    let mut page = session.run(&format!(
        "__kikito.read({{ offset: {offset}, query: {query}, scope: {scope}, \
         maxText: {MAX_PAGE_TEXT}, maxElements: {MAX_ELEMENTS}, first: {first} }})"
    ))?;
    note_refs(&session.target.id, &page);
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
        .map_err(unknown)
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
    is_script_error(error)
        || !["__kikito.find(null", "__kikito.named("]
            .iter()
            .any(|lookup| expression.starts_with(lookup))
}

/// Waits until the element of `expression` exists, and refuses a number whose element is now about
/// something else.
fn await_element(session: &mut Session, expression: &str) -> Result<(), String> {
    let by_number =
        expression.starts_with("__kikito.find(") && !expression.starts_with("__kikito.find(null");
    let deadline = Instant::now() + ELEMENT_WAIT;
    loop {
        match session.run(&format!("__kikito.same({expression}, {by_number})")) {
            Ok(_) => return Ok(()),
            Err(error)
                if session.crashed || is_final(expression, &error) || Instant::now() > deadline =>
            {
                return Err(error);
            }
            Err(_) => thread::sleep(Duration::from_millis(50)),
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
        thread::sleep(Duration::from_millis(50));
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
                "informe onde clicar: ref (de browser_read), label, selector, ou x e y juntos"
                    .to_owned(),
            );
        }
    };
    let mut session = acting_session(arguments)?;
    session.mark();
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
                session.acted = true;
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
    let mut info = session.outcome();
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
    session.mark();
    let reach = session.run(&format!("__kikito.expectKey({})", key.is_modifier()))?;
    press_key(&mut session, name)?;
    let received = received_key(&mut session)?;
    if key.key == "Enter" || matches!(received, Received::PageChanged) {
        session.wait_until_loaded(Duration::from_secs(5));
    }
    let mut info = session.outcome();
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
        thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn eval(arguments: &Value) -> ToolResult {
    let expression = required_string(arguments, "expression")?;
    let mut session = acting_session(arguments)?;
    session.acted = true;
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
    let mut session = session(arguments)?;
    let only_errors = flag(arguments, "only_errors");
    let entries: Vec<Value> = watch::watcher(&session.target.id)
        .map(|watcher| {
            watcher.settle();
            watcher.console(flag(arguments, "clear"))
        })
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| !only_errors || watch::is_error(entry))
        .collect();
    let mut report = json!({
        "target_id": session.target.id,
        "url": session.page_info()["url"],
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
    if !flag(arguments, "all") {
        return close_page(arguments);
    }
    let tests = testing::close_all()?;
    let live = if pages::opened().is_empty() {
        Vec::new()
    } else {
        live_pages(arguments)?.1
    };
    let close = &|target: String| {
        // Kikito may have released the page of a tab that is still there.
        let target = if live.iter().any(|page| page.id == target) {
            target
        } else if let Some(revived) = pages::revive(&target) {
            revived
        } else {
            pages::forget(&target);
            return None;
        };
        Some(close_page(&json!({ "target_id": target })))
    };
    let results: Vec<ToolResult> = thread::scope(|scope| {
        let closing: Vec<_> = pages::opened()
            .into_iter()
            .map(|target| scope.spawn(move || close(target)))
            .collect();
        closing
            .into_iter()
            .filter_map(|closing| closing.join().ok().flatten())
            .collect()
    });
    let closed = results.iter().filter(|result| result.is_ok()).count() as u64 + tests;
    let failures: Vec<String> = results.into_iter().filter_map(Result::err).collect();
    if failures.is_empty() {
        Ok(format!("{closed} aba(s) que você abriu foram fechadas."))
    } else {
        Err(format!("{closed} fechada(s). {}", failures.join(" ")))
    }
}

fn close_page(arguments: &Value) -> ToolResult {
    if !is_external(arguments)
        && let Some(page) = string_arg(arguments, "target_id")
            .map(str::to_owned)
            .or_else(remembered)
            .and_then(|target| testing::page(&target))
    {
        testing::close(&page.id)?;
        return Ok(format!("Aba de teste {} fechada.", page.id));
    }
    let mut session = find_session(arguments)?;
    session.kept = false;
    let (endpoint, _) = live_pages(arguments)?;
    let target = session.target.id.clone();
    if is_external(arguments) || session.probe().is_err() {
        // A standalone Chromium owns its targets, and a stuck page cannot close itself.
        http_client()?
            .get(format!("{endpoint}/json/close/{target}"))
            .send()
            .map_err(|err| format!("falha ao fechar {target}: {err}"))?;
    } else {
        // Kikito owns its tabs: the page asks to close its window and Kikito closes the tab.
        session.accept_dialogs = Some(false);
        let _ = session.eval("setTimeout(() => window.close(), 0), true");
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        // The connection ends with the page.
        if session
            .listen(Duration::from_millis(100), |_| false)
            .is_err()
        {
            thread::sleep(Duration::from_millis(20));
        }
        if list_pages(&endpoint).is_ok_and(|pages| pages.iter().all(|page| page.id != target)) {
            pages::forget(&target);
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
    let apart = is_apart(arguments, &session.target.id);
    while Instant::now() < deadline {
        if !apart {
            pages::claim(&session.target.id)?;
        }
        match session.eval_within(&condition, time_left(deadline)) {
            Ok(Value::Bool(true)) => return pretty(&session.page_info()),
            Err(error) if is_script_error(&error) => {
                return Err(format!("condição inválida: {}", page_error(&error)));
            }
            Err(_) if session.crashed => session.recover()?,
            Ok(_) | Err(_) => {}
        }
        if session
            .listen(Duration::from_millis(100), |page| page.crashed)
            .is_err()
            && session.reconnect().is_err()
            && !session.crashed
        {
            return Err(format!("a página fechou. Até então, {failure}."));
        }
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

#[cfg(test)]
mod real_tests;
