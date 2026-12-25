//! The one process that owns the test browser.
//!
//! Each agent has an MCP server of its own, and a browser for each would leave nobody to limit how
//! many pages the computer runs. So the first server to need it starts this process, which opens a
//! single browser, gives each agent contexts that share nothing with the others, and ends when
//! nobody uses it.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use uuid::Uuid;

use super::edge::{self, FromBrowser, Launched};
use super::wire::{self, Commands, Incoming, Link, Outgoing};

/// Ids of the commands of this process. Those of the agents' pages are smaller, and Chromium takes
/// only 32-bit ids.
const FIRST_OWN_ID: u64 = 1_500_000_000;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
/// How long an agent waits for a page when every place is taken.
pub(super) const PLACE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the browser stays open without agents, for the next one to find it warm.
const UNUSED: Duration = Duration::from_secs(60);
/// How long it stays open for agents that have no page. Closing it ends their test sign-ins.
const FORGOTTEN: Duration = Duration::from_secs(15 * 60);
/// Below this much free memory new pages wait, before Windows starts refusing memory to programs.
pub(super) const SPARE_MEMORY: u64 = 2 * 1024 * 1024 * 1024;

/// How many pages may be open at once, for all agents.
fn page_limit() -> usize {
    thread::available_parallelism()
        .map_or(8, |cores| cores.get() * 2)
        .clamp(8, 48)
}

/// Where the browser's data and address are kept.
pub(super) fn folder() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .ok_or("o navegador de testes por enquanto só existe no Windows")?;
    Ok(PathBuf::from(base).join("warp").join("KikitoTestes"))
}

pub(super) fn address_file(folder: &Path) -> PathBuf {
    folder.join("endereco")
}

/// What the process says in its only line of output, for whoever started it.
pub(super) const READY: &str = "pronto";
/// Another process already owns the browser.
pub(super) const TAKEN: &str = "ocupado";

/// Runs the process until nobody uses the browser.
pub(crate) fn run() -> Result<(), String> {
    let folder = folder()?;
    fs::create_dir_all(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let lock =
        File::create(folder.join("dono")).map_err(|err| format!("{}: {err}", folder.display()))?;
    if lock.try_lock().is_err() {
        println!("{TAKEN}");
        return Ok(());
    }
    end_children_with_this_process()?;
    let broker = Broker::start(&folder.join("perfil"))?;
    let address = address_file(&folder);
    fs::write(&address, &broker.address).map_err(|err| format!("{}: {err}", address.display()))?;
    println!("{READY}");
    broker.wait_until_unused();
    let _ = fs::remove_file(&address);
    broker.close();
    Ok(())
}

#[cfg(windows)]
fn end_children_with_this_process() -> Result<(), String> {
    command::windows::JobObject::new()
        .kill_children_on_close()
        .assign_current_process()
        .create()
        .map_err(|err| err.to_string())
}

#[cfg(not(windows))]
fn end_children_with_this_process() -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
pub(super) fn free_memory() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..MEMORYSTATUSEX::default()
    };
    // SAFETY: the structure is initialized and says its own size.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return u64::MAX;
    }
    status.ullAvailPhys.min(status.ullAvailPageFile)
}

#[cfg(not(windows))]
pub(super) fn free_memory() -> u64 {
    u64::MAX
}

#[derive(Default)]
struct State {
    /// The contexts of each connected agent, by the name it gave them.
    agents: HashMap<String, BTreeMap<String, String>>,
    /// Where the messages of each session go. The connection ends when its sender is dropped.
    sessions: HashMap<String, Sender<String>>,
    pages: HashSet<String>,
    /// Places taken by pages still opening.
    opening: usize,
    /// Tickets waiting for a place, in arrival order.
    line: VecDeque<u64>,
    next_ticket: u64,
    /// The browser ended.
    gone: bool,
}

pub(super) struct Broker {
    /// Where agents connect. Whoever knows it controls the test browser.
    pub(super) address: String,
    browser: Commands,
    process: Mutex<Child>,
    limit: usize,
    state: Mutex<State>,
    changed: Condvar,
    /// Held while a context is created, so that each name gets only one.
    creating: Mutex<()>,
    last_use: Mutex<Instant>,
}

impl Broker {
    pub(super) fn start(profile: &Path) -> Result<Arc<Self>, String> {
        Self::with_limit(profile, page_limit())
    }

    pub(super) fn with_limit(profile: &Path, limit: usize) -> Result<Arc<Self>, String> {
        let failed = |error: std::io::Error| format!("não foi possível abrir o endereço: {error}");
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let key = format!("/{}", Uuid::new_v4().simple());
        let Launched {
            incoming,
            outgoing,
            process,
        } = edge::launch(profile)?;
        let broker = Arc::new(Self {
            address: format!("ws://127.0.0.1:{port}{key}"),
            browser: Commands::new(outgoing, FIRST_OWN_ID),
            process: Mutex::new(process),
            limit,
            state: Mutex::default(),
            changed: Condvar::new(),
            creating: Mutex::default(),
            last_use: Mutex::new(Instant::now()),
        });
        let reader = broker.clone();
        thread::spawn(move || reader.deliver(incoming));
        broker
            .ask("Target.setDiscoverTargets", json!({ "discover": true }))
            .map_err(|error| {
                broker.close();
                format!(
                    "o navegador de testes não respondeu ({error}). Se este computador é de uma \
                     empresa, as políticas RemoteDebuggingAllowed ou HeadlessModeEnabled podem \
                     proibi-lo. Use browser_open sem test, que abre a aba no Kikito."
                )
            })?;
        let server = broker.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (broker, key) = (server.clone(), key.clone());
                // A client that gives up or has the wrong address is no concern of the others.
                thread::spawn(move || {
                    let _ = broker.receive(stream, &key);
                });
            }
        });
        Ok(broker)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ask(&self, method: &str, params: Value) -> Result<Value, String> {
        self.browser.ask(method, params, None, ANSWER_TIMEOUT)
    }

    fn note_use(&self) {
        *self.last_use.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn wait_until_unused(&self) {
        loop {
            thread::sleep(Duration::from_secs(1));
            let state = self.state();
            if state.gone {
                return;
            }
            let patience = if state.agents.is_empty() {
                UNUSED
            } else {
                FORGOTTEN
            };
            let unused = self
                .last_use
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .elapsed();
            if state.pages.is_empty() && state.opening == 0 && unused > patience {
                return;
            }
        }
    }

    /// Closes the browser, by force if it takes long.
    pub(super) fn close(&self) {
        let _ = self
            .browser
            .ask("Browser.close", json!({}), None, Duration::from_secs(2));
        self.browser.end();
        let mut process = self.process.lock().unwrap_or_else(PoisonError::into_inner);
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(process.try_wait(), Ok(None)) {
            if Instant::now() > deadline {
                let _ = process.kill();
                let _ = process.wait();
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Hands what the browser says to whom it concerns.
    fn deliver(&self, mut incoming: FromBrowser) {
        while let Some(text) = incoming.next() {
            let Ok(mut message) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            if let Some(session) = message["sessionId"].as_str() {
                let receiver = self.state().sessions.get(session).cloned();
                if let (Some(receiver), Some(fields)) = (receiver, message.as_object_mut()) {
                    fields.remove("sessionId");
                    let _ = receiver.send(message.to_string());
                }
                continue;
            }
            if self.browser.settle(&message) {
                continue;
            }
            let params = &message["params"];
            match message["method"].as_str() {
                Some("Target.targetDestroyed") => {
                    if let Some(target) = params["targetId"].as_str() {
                        self.state().pages.remove(target);
                        self.note_use();
                        self.changed.notify_all();
                    }
                }
                Some("Target.detachedFromTarget") => {
                    if let Some(session) = params["sessionId"].as_str() {
                        self.state().sessions.remove(session);
                    }
                }
                Some(_) | None => {}
            }
        }
        self.browser.end();
        let mut state = self.state();
        state.gone = true;
        state.sessions.clear();
        drop(state);
        self.changed.notify_all();
    }

    fn receive(self: Arc<Self>, stream: TcpStream, key: &str) -> Result<(), String> {
        let (incoming, outgoing, path) = wire::welcome(stream, |path| {
            path.strip_prefix(key)
                .is_some_and(|rest| rest.starts_with('/'))
        })?;
        let parts: Vec<&str> = path[key.len() + 1..].split('/').collect();
        match parts[..] {
            [agent] => self.serve_agent(agent, incoming, outgoing),
            [agent, target] => return self.serve_page(agent, target, incoming, outgoing),
            _ => outgoing.hang_up(),
        }
        Ok(())
    }

    /// Answers the requests of an agent until it leaves, and then takes back all it had.
    fn serve_agent(self: Arc<Self>, agent: &str, mut incoming: Incoming, outgoing: Outgoing) {
        self.note_use();
        self.state()
            .agents
            .insert(agent.to_owned(), BTreeMap::new());
        let outgoing = Arc::new(outgoing);
        while let Some(text) = incoming.next() {
            let Ok(request) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            self.note_use();
            let (broker, agent, outgoing) = (self.clone(), agent.to_owned(), outgoing.clone());
            // A request that waits for a place must not hold the one that closes a page.
            thread::spawn(move || {
                let reply = match broker.answer(&agent, &request) {
                    Ok(result) => json!({ "id": request["id"], "result": result }),
                    Err(error) => json!({ "id": request["id"], "error": { "message": error } }),
                };
                let _ = outgoing.send(reply.to_string());
            });
        }
        // Whoever is creating a context for this agent finishes first, so that none is left over.
        let creating = self.creating.lock().unwrap_or_else(PoisonError::into_inner);
        let contexts = self.state().agents.remove(agent).unwrap_or_default();
        drop(creating);
        for context in contexts.into_values() {
            self.dispose(&context);
        }
        self.note_use();
        self.changed.notify_all();
    }

    fn dispose(&self, context: &str) {
        let _ = self.ask(
            "Target.disposeBrowserContext",
            json!({ "browserContextId": context }),
        );
    }

    fn answer(&self, agent: &str, request: &Value) -> Result<Value, String> {
        let params = &request["params"];
        match request["method"].as_str().unwrap_or_default() {
            "open" => self.open(agent, params["context"].as_str().unwrap_or_default()),
            "close" => self.close_page(agent, params["targetId"].as_str().unwrap_or_default()),
            "list" => Ok(json!(self.pages_of(agent)?)),
            "reset" => self.reset(agent),
            method => Err(format!("pedido desconhecido: {method}")),
        }
    }

    fn open(&self, agent: &str, name: &str) -> Result<Value, String> {
        self.take_place(agent)?;
        let created = self.context(agent, name).and_then(|context| {
            self.ask(
                "Target.createTarget",
                json!({ "url": "about:blank", "browserContextId": context }),
            )
        });
        let mut state = self.state();
        state.opening -= 1;
        if let Ok(created) = &created
            && let Some(target) = created["targetId"].as_str()
        {
            state.pages.insert(target.to_owned());
        }
        drop(state);
        self.changed.notify_all();
        created
    }

    /// The agent's context called `name`, created on first use.
    fn context(&self, agent: &str, name: &str) -> Result<String, String> {
        let _creating = self.creating.lock().unwrap_or_else(PoisonError::into_inner);
        let known = self
            .state()
            .agents
            .get(agent)
            .ok_or("esse agente já saiu")?
            .get(name)
            .cloned();
        if let Some(context) = known {
            return Ok(context);
        }
        let created = self.ask("Target.createBrowserContext", json!({}))?;
        let context = created["browserContextId"]
            .as_str()
            .ok_or("o navegador de testes não criou o contexto")?
            .to_owned();
        // A test that clicks on a download would otherwise leave files on the user's computer.
        let _ = self.ask(
            "Browser.setDownloadBehavior",
            json!({ "behavior": "deny", "browserContextId": context }),
        );
        if let Some(contexts) = self.state().agents.get_mut(agent) {
            contexts.insert(name.to_owned(), context.clone());
        }
        Ok(context)
    }

    /// Waits in line for one of the places all agents share.
    fn take_place(&self, agent: &str) -> Result<(), String> {
        let deadline = Instant::now() + PLACE_TIMEOUT;
        let mut state = self.state();
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.line.push_back(ticket);
        let outcome = loop {
            if state.gone {
                break Err("o navegador de testes fechou".to_owned());
            }
            if !state.agents.contains_key(agent) {
                break Err("esse agente já saiu".to_owned());
            }
            let full = state.pages.len() + state.opening >= self.limit;
            let first = state.line.front() == Some(&ticket);
            if first && !full && free_memory() > SPARE_MEMORY {
                state.opening += 1;
                break Ok(());
            }
            if Instant::now() > deadline {
                break Err(if full || !first {
                    format!(
                        "as {} abas de teste que cabem neste computador estão em uso. Feche as \
                         suas com browser_close e tente de novo.",
                        self.limit
                    )
                } else {
                    "o computador está com pouca memória livre para abrir outra aba de teste. \
                     Feche as suas com browser_close, ou espere."
                        .to_owned()
                });
            }
            (state, _) = self
                .changed
                .wait_timeout(state, Duration::from_millis(500))
                .unwrap_or_else(PoisonError::into_inner);
        };
        state.line.retain(|waiting| *waiting != ticket);
        drop(state);
        self.changed.notify_all();
        outcome
    }

    /// The pages in the agent's contexts, including those its pages opened.
    fn pages_of(&self, agent: &str) -> Result<Vec<Value>, String> {
        let names: HashMap<String, String> = self
            .state()
            .agents
            .get(agent)
            .into_iter()
            .flatten()
            .map(|(name, context)| (context.clone(), name.clone()))
            .collect();
        let answer = self.ask("Target.getTargets", json!({}))?;
        Ok(answer["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|page| page["type"] == "page")
            .filter_map(|page| {
                let name = names.get(page["browserContextId"].as_str()?)?;
                Some(json!({
                    "targetId": page["targetId"],
                    "title": page["title"],
                    "url": page["url"],
                    "context": name,
                }))
            })
            .collect())
    }

    fn check_owner(&self, agent: &str, target: &str) -> Result<(), String> {
        let pages = self.pages_of(agent)?;
        if pages.iter().any(|page| page["targetId"] == target) {
            Ok(())
        } else {
            Err(format!("a aba de teste {target} não existe mais"))
        }
    }

    fn close_page(&self, agent: &str, target: &str) -> Result<Value, String> {
        self.check_owner(agent, target)?;
        self.ask("Target.closeTarget", json!({ "targetId": target }))?;
        let (state, _) = self
            .changed
            .wait_timeout_while(self.state(), Duration::from_secs(5), |state| {
                state.pages.contains(target) && !state.gone
            })
            .unwrap_or_else(PoisonError::into_inner);
        if state.pages.contains(target) {
            return Err(format!("a aba de teste {target} não fechou"));
        }
        Ok(json!({}))
    }

    /// Closes the agent's pages and forgets its test sign-ins.
    fn reset(&self, agent: &str) -> Result<Value, String> {
        let closed = self.pages_of(agent)?.len();
        let contexts = self
            .state()
            .agents
            .get_mut(agent)
            .map(std::mem::take)
            .unwrap_or_default();
        for context in contexts.into_values() {
            self.dispose(&context);
        }
        Ok(json!({ "closed": closed }))
    }

    /// Carries the DevTools conversation with one page, as the browser's own address would.
    fn serve_page(
        &self,
        agent: &str,
        target: &str,
        mut incoming: Incoming,
        outgoing: Outgoing,
    ) -> Result<(), String> {
        let attached = self.check_owner(agent, target).and_then(|()| {
            self.ask(
                "Target.attachToTarget",
                json!({ "targetId": target, "flatten": true }),
            )
        });
        let session = match &attached {
            Ok(attached) => attached["sessionId"].as_str().unwrap_or_default(),
            Err(error) => {
                outgoing.hang_up();
                return Err(error.clone());
            }
        };
        let (sender, messages) = channel::<String>();
        self.state().sessions.insert(session.to_owned(), sender);
        // Its own thread, so that a client slow to read does not hold the others.
        thread::spawn(move || {
            while let Ok(message) = messages.recv() {
                if outgoing.send(message).is_err() {
                    break;
                }
            }
            outgoing.hang_up();
        });
        while let Some(text) = incoming.next() {
            let Ok(mut command) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let method = command["method"].as_str().unwrap_or_default();
            if ["Browser.", "Target."]
                .iter()
                .any(|domain| method.starts_with(domain))
            {
                let error = format!("{method} não é aceito numa aba de teste");
                let reply = json!({ "id": command["id"], "error": { "message": error } });
                if let Some(sender) = self.state().sessions.get(session) {
                    let _ = sender.send(reply.to_string());
                }
                continue;
            }
            command["sessionId"] = json!(session);
            if self.browser.forward(command.to_string()).is_err() {
                break;
            }
        }
        if self.state().sessions.remove(session).is_some() {
            let _ = self.ask("Target.detachFromTarget", json!({ "sessionId": session }));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "broker_tests.rs"]
mod tests;
