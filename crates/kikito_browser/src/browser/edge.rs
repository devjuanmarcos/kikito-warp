//! Starts the Edge installed on this computer without a window, spoken to through pipes: unlike a
//! port, nothing else on the computer can reach them, and the browser ends with them.

use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Mutex, PoisonError};

use super::wire::Link;

/// Edge first: every Windows has it.
const BROWSERS: [&str; 2] = [
    r"Microsoft\Edge\Application\msedge.exe",
    r"Google\Chrome\Application\chrome.exe",
];

const SWITCHES: [&str; 16] = [
    "--headless=new",
    "--remote-debugging-pipe",
    // Edge would otherwise start itself again and lose the pipes.
    "--edge-skip-compat-layer-relaunch",
    "--no-startup-window",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-extensions",
    "--disable-renderer-backgrounding",
    "--disable-sync",
    "--mute-audio",
    "--window-size=1280,800",
];

pub(super) struct FromBrowser(BufReader<PipeReader>);

impl FromBrowser {
    /// The next message, or `None` once the browser ends.
    pub(super) fn next(&mut self) -> Option<String> {
        let mut message = Vec::new();
        self.0.read_until(0, &mut message).ok()?;
        (message.pop() == Some(0)).then(|| String::from_utf8_lossy(&message).into_owned())
    }
}

pub(super) struct ToBrowser(Mutex<Option<PipeWriter>>);

impl Link for ToBrowser {
    fn send(&self, text: String) -> Result<(), String> {
        let mut message = text.into_bytes();
        message.push(0);
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .ok_or("o navegador de testes fechou")?
            .write_all(&message)
            .map_err(|err| err.to_string())
    }

    fn hang_up(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub(super) struct Launched {
    pub(super) incoming: FromBrowser,
    pub(super) outgoing: ToBrowser,
    pub(super) process: Child,
}

fn installed() -> Option<PathBuf> {
    let folders: Vec<PathBuf> = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .collect();
    BROWSERS
        .into_iter()
        .flat_map(|program| folders.iter().map(move |folder| folder.join(program)))
        .find(|path| path.is_file())
}

/// Starts the browser with its data in `profile`, apart from the one the user browses with.
pub(super) fn launch(profile: &Path) -> Result<Launched, String> {
    let program = installed().ok_or(
        "não achei o Microsoft Edge nem o Google Chrome neste computador. Use browser_open sem \
         test, que abre a aba no Kikito.",
    )?;
    let failed = |error: io::Error| format!("falha ao abrir {}: {error}", program.display());
    let (browser_reads, writer) = io::pipe().map_err(failed)?;
    let (reader, browser_writes) = io::pipe().map_err(failed)?;
    let mut command = Command::new(&program);
    command
        .args(SWITCHES)
        .arg(format!("--user-data-dir={}", profile.display()));
    give_pipes(&mut command, &browser_reads, &browser_writes).map_err(failed)?;
    let process = command.spawn().map_err(failed)?;
    Ok(Launched {
        incoming: FromBrowser(BufReader::new(reader)),
        outgoing: ToBrowser(Mutex::new(Some(writer))),
        process,
    })
}

#[cfg(windows)]
fn give_pipes(command: &mut Command, reads: &PipeReader, writes: &PipeWriter) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use std::process::Stdio;

    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};

    let (reads, writes) = (reads.as_raw_handle(), writes.as_raw_handle());
    for handle in [reads, writes] {
        // SAFETY: both pipes are open for as long as they are borrowed here.
        unsafe { SetHandleInformation(HANDLE(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
            .map_err(io::Error::other)?;
    }
    command
        .arg(format!(
            "--remote-debugging-io-pipes={},{}",
            reads as usize, writes as usize
        ))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(())
}

#[cfg(not(windows))]
fn give_pipes(_: &mut Command, _: &PipeReader, _: &PipeWriter) -> io::Result<()> {
    Err(io::Error::other(
        "o navegador de testes por enquanto só existe no Windows",
    ))
}
