use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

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
    pub pid: u32,
    pub id: String,
    pub status: SessionStatus,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    pid: u32,
    session_id: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    updated_at: u64,
}

impl From<Record> for Session {
    fn from(record: Record) -> Self {
        Self {
            pid: record.pid,
            id: record.session_id,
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
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".claude")))
}

/// The session started inside the shell `shell_pid`, found through the process tree.
pub fn session_for_shell(claude: &Path, shell_pid: u32) -> Option<Session> {
    let records = open_sessions(claude);
    if records.is_empty() {
        return None;
    }
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let parent = |pid: u32| {
        system
            .process(Pid::from_u32(pid))
            .and_then(|process| process.parent())
            .map(Pid::as_u32)
    };
    newest_descendant(records, shell_pid, parent)
}

/// The current state of a session found before. The same process gets another transcript after
/// `/clear`.
pub fn session_by_pid(claude: &Path, pid: u32) -> Option<Session> {
    let bytes = std::fs::read(claude.join("sessions").join(format!("{pid}.json"))).ok()?;
    serde_json::from_slice::<Record>(&bytes)
        .ok()
        .map(Session::from)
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

fn newest_descendant(
    records: Vec<Record>,
    shell_pid: u32,
    parent: impl Fn(u32) -> Option<u32>,
) -> Option<Session> {
    records
        .into_iter()
        .filter(|record| descends_from(record.pid, shell_pid, &parent))
        .max_by_key(|record| record.updated_at)
        .map(Session::from)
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
