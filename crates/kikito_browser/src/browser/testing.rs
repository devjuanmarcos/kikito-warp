//! This agent's pages in the test browser, which has no window and none of the user's sign-ins.

use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use uuid::Uuid;

use super::broker::{self, PLACE_TIMEOUT, READY, TAKEN};
use super::wire::{self, Commands};
use super::{PageTarget, idle};
use crate::update::spawn_detached;

/// The browser may have to start.
const START_TIMEOUT: Duration = Duration::from_secs(45);
/// The name of the process, as an argument of `kikito-browser`.
pub(crate) const PROCESS: &str = "test-browser";

/// A page of the test browser and the context it is in.
pub(super) struct TestPage {
    pub(super) page: PageTarget,
    pub(super) context: String,
}

pub(super) struct Client {
    commands: Commands,
    /// Where the pages of this agent are.
    address: String,
    ended: AtomicBool,
}

static CLIENT: Mutex<Option<Arc<Client>>> = Mutex::new(None);
/// Addresses of the pages, by id.
static PAGES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

impl Client {
    pub(super) fn connect(broker: &str) -> Result<Arc<Self>, String> {
        let address = format!("{broker}/{}", Uuid::new_v4().simple());
        let (mut incoming, outgoing) = wire::dial(&address)?;
        let client = Arc::new(Self {
            commands: Commands::new(outgoing, 1),
            address,
            ended: AtomicBool::new(false),
        });
        let reader = client.clone();
        thread::spawn(move || {
            while let Some(text) = incoming.next() {
                if let Ok(message) = serde_json::from_str(&text) {
                    reader.commands.settle(&message);
                }
            }
            reader.ended.store(true, Ordering::Release);
            reader.commands.end();
        });
        Ok(client)
    }

    pub(super) fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        let timeout = PLACE_TIMEOUT + Duration::from_secs(30);
        self.commands.ask(method, params, None, timeout)
    }

    pub(super) fn page_address(&self, target: &str) -> String {
        format!("{}/{target}", self.address)
    }
}

/// The connection already open to the test browser, if it still is.
fn connected() -> Option<Arc<Client>> {
    let mut client = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    if client
        .as_ref()
        .is_some_and(|client| client.ended.load(Ordering::Acquire))
    {
        *client = None;
        forget_all();
    }
    client.clone()
}

/// Connects to the test browser, starting it when it is not running.
fn connect() -> Result<Arc<Client>, String> {
    static CONNECTING: Mutex<()> = Mutex::new(());
    let _connecting = CONNECTING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(client) = connected() {
        return Ok(client);
    }
    let address_file = broker::address_file(&broker::folder()?);
    let deadline = Instant::now() + START_TIMEOUT;
    let mut starts = 0;
    loop {
        if let Ok(address) = fs::read_to_string(&address_file)
            && let Ok(client) = Client::connect(address.trim())
        {
            use_client(client.clone());
            return Ok(client);
        }
        if Instant::now() > deadline || starts == 5 {
            return Err("o navegador de testes não abriu a tempo. Tente de novo.".to_owned());
        }
        starts += 1;
        if start(deadline)? == TAKEN {
            // Another agent is starting it, or it is on its way out.
            thread::sleep(Duration::from_secs(1));
        }
    }
}

pub(super) fn use_client(client: Arc<Client>) {
    *CLIENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(client);
}

/// Starts the process that owns the browser, and returns what it answered.
fn start(deadline: Instant) -> Result<String, String> {
    let failed = |error: io::Error| format!("falha ao abrir o navegador de testes: {error}");
    let mut command = Command::new(std::env::current_exe().map_err(failed)?);
    command
        .arg(PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    keep_own_streams();
    let mut process = spawn_detached(command).map_err(failed)?;
    let output = process.stdout.take();
    let (sender, answer) = channel();
    thread::spawn(move || {
        let mut line = String::new();
        if let Some(output) = output {
            let _ = BufReader::new(output).read_line(&mut line);
        }
        let _ = sender.send(line);
        let _ = process.wait();
    });
    let line = answer
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| "o navegador de testes não abriu a tempo. Tente de novo.".to_owned())?;
    match line.trim() {
        answer @ (READY | TAKEN) => Ok(answer.to_owned()),
        "" => Err("o navegador de testes fechou ao abrir".to_owned()),
        error => Err(error.to_owned()),
    }
}

/// Keeps the process, which outlives this one, from holding the streams of the MCP client open.
#[cfg(windows)]
fn keep_own_streams() {
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::{
        HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation,
    };

    for handle in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        // SAFETY: the standard streams stay open; a missing one is refused with an error.
        let _ =
            unsafe { SetHandleInformation(HANDLE(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
    }
}

#[cfg(not(windows))]
fn keep_own_streams() {}

fn target_of(address: String, id: &str) -> PageTarget {
    PageTarget {
        id: id.to_owned(),
        title: String::new(),
        url: String::new(),
        ws_url: address,
    }
}

/// The page `target`, when it is one of the test browser.
pub(super) fn page(target: &str) -> Option<PageTarget> {
    let pages = PAGES.lock().unwrap_or_else(PoisonError::into_inner);
    let address = pages.get(target)?.clone();
    Some(target_of(address, target))
}

fn note(client: &Client, target: &str) -> PageTarget {
    let address = client.page_address(target);
    PAGES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(target.to_owned(), address.clone());
    target_of(address, target)
}

pub(super) fn forget(target: &str) {
    idle::forget(target);
    PAGES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(target);
}

fn forget_all() {
    idle::forget_all();
    PAGES.lock().unwrap_or_else(PoisonError::into_inner).clear();
}

/// Opens an empty page in this agent's context called `context`.
pub(super) fn open(context: &str) -> Result<PageTarget, String> {
    let params = json!({ "context": context });
    let mut client = connect()?;
    let mut opened = client.ask("open", params.clone());
    if opened.is_err() && connected().is_none() {
        // It was closing for lack of use when we arrived.
        client = connect()?;
        opened = client.ask("open", params);
    }
    let opened = opened?;
    let target = opened["targetId"]
        .as_str()
        .ok_or("o navegador de testes não criou a aba")?;
    Ok(note(&client, target))
}

pub(super) fn close(target: &str) -> Result<(), String> {
    forget(target);
    connected()
        .ok_or("o navegador de testes já fechou, e a aba com ele")?
        .ask("close", json!({ "targetId": target }))
        .map(|_| ())
}

/// Closes every page of this agent and forgets its test sign-ins. Returns how many pages it had.
pub(super) fn close_all() -> Result<u64, String> {
    let Some(client) = connected() else {
        return Ok(0);
    };
    let answer = client.ask("reset", json!({}))?;
    forget_all();
    Ok(answer["closed"].as_u64().unwrap_or_default())
}

/// This agent's pages, including those its pages opened.
pub(super) fn list() -> Vec<TestPage> {
    let Some(client) = connected() else {
        return Vec::new();
    };
    let pages = client.ask("list", json!({})).unwrap_or_default();
    pages
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|page| {
            let text = |name: &str| page[name].as_str().unwrap_or_default().to_owned();
            Some(TestPage {
                page: PageTarget {
                    title: text("title"),
                    url: text("url"),
                    ..note(&client, page["targetId"].as_str()?)
                },
                context: text("context"),
            })
        })
        .collect()
}
