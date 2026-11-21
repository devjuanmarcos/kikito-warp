use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use super::PtyOptions;
use super::recovery_bootstrap;
use super::recovery_connection::RecoveryConnection;
use super::recovery_dispatch::{ConnectionEnd, serve_connection};
use super::recovery_host::RecoveryHost;
use super::recovery_launch::RecoveryEndpoint;
use super::recovery_session::RecoverySession;
use super::recovery_store::RecoveryStore;
use super::recovery_transport::RestrictedPipe;

const MAX_RETAINED_OUTPUT: usize = 2 * 1024 * 1024;
const MAX_BOOTSTRAP_OUTPUT: usize = 64 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct HostInit {
    pub token: [u8; 32],
    pub options: PtyOptions,
    pub store_key: Option<String>,
}

pub(super) fn run_from_stdio(pipe_name: &str) -> anyhow::Result<()> {
    run_from_stdio_with(pipe_name, RecoveryHost::spawn)
}

fn run_from_stdio_with(
    pipe_name: &str,
    spawn: impl FnOnce(PtyOptions, Arc<Mutex<RecoverySession>>, Arc<Condvar>) -> anyhow::Result<RecoveryHost>,
) -> anyhow::Result<()> {
    if !valid_pipe_name(pipe_name) {
        anyhow::bail!("invalid recovery pipe name");
    }
    let init: HostInit = recovery_bootstrap::read_message(&mut io::stdin().lock())?;
    let root = warp_core::paths::state_dir();
    let store = (!root.as_os_str().is_empty()).then(|| RecoveryStore::new(root.join("terminal-recovery-v1")));
    serve_with_cleanup(pipe_name, init, store.as_ref(), |pid| {
        let mut stdout = io::stdout().lock();
        stdout.write_all(&pid.to_le_bytes())?;
        stdout.flush()
    }, spawn)
}

pub(super) fn valid_pipe_name(pipe_name: &str) -> bool {
    const PREFIX: &str = r"\\.\pipe\kikito-terminal-recovery-";
    pipe_name.strip_prefix(PREFIX)
        .is_some_and(|suffix| suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn serve_with_cleanup(
    name: &str,
    init: HostInit,
    store: Option<&RecoveryStore>,
    on_ready: impl FnOnce(u32) -> io::Result<()>,
    spawn: impl FnOnce(PtyOptions, Arc<Mutex<RecoverySession>>, Arc<Condvar>) -> anyhow::Result<RecoveryHost>,
) -> anyhow::Result<()> {
    let endpoint = RecoveryEndpoint { pipe_name: name.to_owned(), token: init.token, shell_starter: init.options.shell_starter.clone() };
    let mut pipe = RestrictedPipe::create(name)?;
    let result = serve_with_pipe(name, &mut pipe, init.token, init.options, on_ready, spawn);
    if let (Some(store), Some(key)) = (store, init.store_key) {
        let _ = endpoint.remove_if_matching(store, &key);
    }
    result
}

#[cfg(test)]
fn serve_with(
    name: &str,
    token: [u8; 32],
    options: PtyOptions,
    on_ready: impl FnOnce(u32) -> io::Result<()>,
    spawn: impl FnOnce(PtyOptions, Arc<Mutex<RecoverySession>>, Arc<Condvar>) -> anyhow::Result<RecoveryHost>,
) -> anyhow::Result<()> {
    let mut pipe = RestrictedPipe::create(name)?;
    serve_with_pipe(name, &mut pipe, token, options, on_ready, spawn)
}

fn serve_with_pipe(
    name: &str,
    pipe: &mut RestrictedPipe,
    token: [u8; 32],
    options: PtyOptions,
    on_ready: impl FnOnce(u32) -> io::Result<()>,
    spawn: impl FnOnce(PtyOptions, Arc<Mutex<RecoverySession>>, Arc<Condvar>) -> anyhow::Result<RecoveryHost>,
) -> anyhow::Result<()> {
    let session = Arc::new(Mutex::new(RecoverySession::with_prefix(token, MAX_RETAINED_OUTPUT, MAX_BOOTSTRAP_OUTPUT)));
    let changed = Arc::new(Condvar::new());
    let host = spawn(options, session.clone(), changed)?;
    let pid = host.pid;
    // The frontend may disappear before receiving the acknowledgement; the shell must survive it.
    let _ = on_ready(pid);

    let (done_tx, done_rx) = mpsc::channel();
    let wake_name = name.to_owned();
    thread::Builder::new()
        .name("recovery-host-watch".to_owned())
        .spawn(move || {
            let result = host.thread.join();
            let _ = done_tx.send(result);
            let _ = OpenOptions::new().read(true).write(true).open(wake_name);
        })?;

    loop {
        if let Ok(result) = done_rx.try_recv() {
            return result.map_err(|_| anyhow::anyhow!("terminal host thread panicked"))?.map_err(Into::into);
        }
        match pipe.connect() {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                let _ = pipe.disconnect();
                continue;
            }
            Err(error) => return Err(error.into()),
        }
        let connection = RecoveryConnection::new(session.clone(), pid);
        let result = serve_connection(pipe, connection, &host.commands);
        let _ = pipe.disconnect();
        if matches!(result, Ok(ConnectionEnd::CloseRequested)) {
            break;
        }
    }

    drop(host.commands);
    match done_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(result) => result.map_err(|_| anyhow::anyhow!("terminal host thread panicked"))?.map_err(Into::into),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(anyhow::anyhow!("terminal host did not shut down")),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(anyhow::anyhow!("terminal host monitor stopped")),
    }
}

#[cfg(test)]
#[path = "recovery_server_tests.rs"]
mod tests;
