use std::io::{self, Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use bincode::Options;
use rand::RngCore;
use rand::rngs::OsRng;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::PtyOptions;
use super::ShellStarter;
use super::recovery_bootstrap;
use super::recovery_server::HostInit;
use super::recovery_store::RecoveryStore;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct RecoveryEndpoint {
    pub pipe_name: String,
    pub token: [u8; 32],
    pub shell_starter: ShellStarter,
}

pub(super) struct LaunchFailure {
    pub error: io::Error,
    pub may_be_running: bool,
}

impl RecoveryEndpoint {
    pub fn prepare(shell_starter: ShellStarter) -> io::Result<Self> {
        let mut randomness = [0; 48];
        OsRng.try_fill_bytes(&mut randomness).map_err(io::Error::other)?;
        let mut pipe_id = [0; 16];
        pipe_id.copy_from_slice(&randomness[..16]);
        let mut token = [0; 32];
        token.copy_from_slice(&randomness[16..]);
        let pipe_name = format!(r"\\.\pipe\kikito-terminal-recovery-{}", Uuid::from_bytes(pipe_id).simple());
        Ok(Self { pipe_name, token, shell_starter })
    }

    pub fn launch(&self, mut options: PtyOptions, store_key: &str) -> Result<u32, LaunchFailure> {
        options.shell_starter = self.shell_starter.clone();
        let executable = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.cleanup_after_failure(store_key);
                return Err(LaunchFailure { error, may_be_running: false });
            }
        };
        let mut command = command::blocking::Command::new(executable);
        #[cfg(feature = "integration_tests")]
        let stderr = if warp_core::channel::ChannelState::channel() == warp_core::channel::Channel::Integration {
            Stdio::inherit()
        } else {
            Stdio::null()
        };
        #[cfg(not(feature = "integration_tests"))]
        let stderr = Stdio::null();
        let child = command
            .arg("recovery-pty-host")
            .arg(&self.pipe_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                self.cleanup_after_failure(store_key);
                return Err(LaunchFailure { error, may_be_running: false });
            }
        };

        let result = await_ready(&mut child, HostInit { token: self.token, options, store_key: Some(store_key.to_owned()) }, STARTUP_TIMEOUT);
        match result {
            Ok(shell_pid) => Ok(shell_pid),
            Err(error) => {
                let failure = classify_startup_failure(&mut child, error);
                if !failure.may_be_running {
                    self.cleanup_after_failure(store_key);
                }
                Err(failure)
            }
        }
    }

    fn cleanup_after_failure(&self, key: &str) {
        let root = warp_core::paths::state_dir();
        if !root.as_os_str().is_empty() {
            let store = RecoveryStore::new(root.join("terminal-recovery-v1"));
            let _ = self.remove_if_matching(&store, key);
        }
    }

    pub fn matches(&self, other: &Self) -> bool {
        self.pipe_name == other.pipe_name && bool::from(self.token.ct_eq(&other.token))
    }

    pub fn save(&self, store: &RecoveryStore, key: &str) -> io::Result<()> {
        let size = bincode::DefaultOptions::new()
            .with_fixint_encoding()
            .with_limit(1024 * 1024 - 8)
            .serialized_size(self)
            .map_err(io::Error::other)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size as usize + 8).map_err(io::Error::other)?;
        recovery_bootstrap::write_message(&mut bytes, self)?;
        store.put(key, &bytes)
    }

    pub fn load(store: &RecoveryStore, key: &str) -> io::Result<Self> {
        let bytes = store.get(key)?;
        Self::decode(&bytes)
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut cursor = io::Cursor::new(bytes);
        let endpoint: Self = recovery_bootstrap::read_message(&mut cursor)?;
        if cursor.position() != bytes.len() as u64 || !super::recovery_server::valid_pipe_name(&endpoint.pipe_name) {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        Ok(endpoint)
    }

    pub fn remove_if_matching(&self, store: &RecoveryStore, key: &str) -> io::Result<bool> {
        store.remove_if(key, |bytes| Ok(self.matches(&Self::decode(bytes)?)))
    }
}

fn classify_startup_failure(child: &mut Child, error: io::Error) -> LaunchFailure {
    LaunchFailure {
        error,
        may_be_running: !matches!(child.try_wait(), Ok(Some(_))),
    }
}

fn await_ready(child: &mut Child, init: impl serde::Serialize + Send + 'static, timeout: Duration) -> io::Result<u32> {
    let mut stdin = child.stdin.take().ok_or_else(|| io::Error::other("missing host stdin"))?;
    let mut stdout = child.stdout.take().ok_or_else(|| io::Error::other("missing host stdout"))?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new().name("recovery-host-startup".to_owned()).spawn(move || {
        let result = (|| {
            recovery_bootstrap::write_message(&mut stdin, &init)?;
            stdin.flush()?;
            drop(stdin);
            let mut bytes = [0; 4];
            stdout.read_exact(&mut bytes)?;
            let pid = u32::from_le_bytes(bytes);
            if pid == 0 {
                return Err(io::Error::from(io::ErrorKind::InvalidData));
            }
            Ok(pid)
        })();
        let _ = tx.send(result);
    })?;
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(io::Error::new(io::ErrorKind::TimedOut, "terminal host startup timed out")),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("terminal host startup stopped")),
    }
}

#[cfg(test)]
#[path = "recovery_launch_tests.rs"]
mod tests;
