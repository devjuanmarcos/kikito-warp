use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

const CONFIG_DIR: &str = "CLAUDE_CONFIG_DIR";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionStatus {
    #[default]
    Idle,
    Working,
    /// Stopped on a permission prompt, a question or another dialog of the terminal.
    Waiting,
}

/// A Claude Code session that is open right now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Session {
    /// The settings folder of its process, which differs between accounts.
    pub claude: PathBuf,
    pub pid: u32,
    pub id: String,
    /// Where Claude was started.
    pub folder: Option<PathBuf>,
    pub status: SessionStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    pid: u32,
    session_id: String,
    #[serde(default)]
    cwd: Option<PathBuf>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    updated_at: u64,
}

impl Record {
    fn read(claude: &Path, pid: u32) -> Option<Self> {
        let bytes = std::fs::read(claude.join("sessions").join(format!("{pid}.json"))).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn into_session(self, claude: PathBuf) -> Session {
        let record = self;
        Session {
            claude,
            pid: record.pid,
            id: record.session_id,
            folder: record.cwd,
            status: match record.status.as_str() {
                "busy" => SessionStatus::Working,
                "waiting" => SessionStatus::Waiting,
                _ => SessionStatus::Idle,
            },
        }
    }
}

/// `$CLAUDE_CONFIG_DIR`, or `~/.claude`.
pub fn claude_folder() -> Option<PathBuf> {
    std::env::var_os(CONFIG_DIR)
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".claude")))
}

/// The session started inside the shell `shell_pid`, found through the process tree. `default` is
/// the settings folder of a Claude that was not told another one.
pub fn session_for_shell(default: &Path, shell_pid: u32) -> Option<Session> {
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let parent = |pid: u32| {
        system
            .process(Pid::from_u32(pid))
            .and_then(|process| process.parent())
            .map(Pid::as_u32)
    };
    let below: Vec<Pid> = system
        .processes()
        .keys()
        .copied()
        .filter(|pid| descends_from(pid.as_u32(), shell_pid, &parent))
        .collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&below),
        false,
        ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
    );
    newest_session(below.into_iter().map(|pid| {
        let claude = system
            .process(pid)
            .and_then(|process| config_folder(process.environ()))
            .unwrap_or_else(|| default.to_owned());
        (pid.as_u32(), claude)
    }))
}

fn config_folder(environment: &[OsString]) -> Option<PathBuf> {
    environment
        .iter()
        .filter_map(|variable| variable.to_str()?.split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case(CONFIG_DIR))
        .map(|(_, folder)| PathBuf::from(folder))
        .filter(|folder| folder.is_absolute())
}

/// The current state of a session found before. The same process gets another transcript after
/// `/clear`.
pub fn session_by_pid(claude: &Path, pid: u32) -> Option<Session> {
    Record::read(claude, pid).map(|record| record.into_session(claude.to_owned()))
}

fn open_sessions(claude: &Path) -> Vec<Record> {
    let Ok(entries) = std::fs::read_dir(claude.join("sessions")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .filter_map(|path| std::fs::read(path).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect()
}

/// The last used session among processes, each with its settings folder.
fn newest_session(processes: impl Iterator<Item = (u32, PathBuf)>) -> Option<Session> {
    processes
        .filter_map(|(pid, claude)| Some((Record::read(&claude, pid)?, claude)))
        .max_by_key(|(record, _)| record.updated_at)
        .map(|(record, claude)| record.into_session(claude))
}

fn descends_from(pid: u32, ancestor: u32, parent: &impl Fn(u32) -> Option<u32>) -> bool {
    // Windows reuses process ids, so a stale parent link can close a loop.
    let mut seen = HashSet::new();
    let mut current = pid;
    while seen.insert(current) {
        if current == ancestor {
            return true;
        }
        match parent(current) {
            Some(next) => current = next,
            None => return false,
        }
    }
    false
}

/// Where the session writes its transcript. `None` until its first message. A conversation moved to
/// another folder leaves the old file behind.
pub fn transcript_path(claude: &Path, session_id: &str) -> Option<PathBuf> {
    if !is_session_id(session_id) {
        return None;
    }
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(claude.join("projects"))
        .ok()?
        .flatten()
        .map(|project| project.path().join(&name))
        .filter(|path| path.is_file())
        .max_by_key(|path| path.metadata().and_then(|file| file.modified()).ok())
}

/// Whether the text is safe to use as a session id in a path and on a command line.
pub fn is_session_id(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

/// Where a conversation is open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OpenIn<T> {
    Nowhere,
    /// In one of the given shells.
    Shell(T),
    /// In another program.
    Elsewhere,
}

/// Finds the process that has the conversation open, among the given shells first.
pub fn find_open_session<T>(claude: &Path, session_id: &str, shells: Vec<(T, u32)>) -> OpenIn<T> {
    let mut records = open_sessions(claude);
    records.retain(|record| record.session_id == session_id);
    if records.is_empty() {
        return OpenIn::Nowhere;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    // A record outlives a crash, and its process id may belong to another program by now.
    records.retain(|record| {
        system
            .process(Pid::from_u32(record.pid))
            .is_some_and(|process| {
                let name = process.name().to_string_lossy().to_lowercase();
                ["claude", "node", "bun"]
                    .iter()
                    .any(|known| name.contains(known))
            })
    });
    let parent = |pid: u32| {
        system
            .process(Pid::from_u32(pid))
            .and_then(|process| process.parent())
            .map(Pid::as_u32)
    };
    place(&records, shells, parent)
}

fn place<T>(
    records: &[Record],
    shells: Vec<(T, u32)>,
    parent: impl Fn(u32) -> Option<u32>,
) -> OpenIn<T> {
    if records.is_empty() {
        return OpenIn::Nowhere;
    }
    shells
        .into_iter()
        .find(|(_, shell)| {
            records
                .iter()
                .any(|record| descends_from(record.pid, *shell, &parent))
        })
        .map_or(OpenIn::Elsewhere, |(shell, _)| OpenIn::Shell(shell))
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
