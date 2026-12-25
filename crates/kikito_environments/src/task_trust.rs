//! Which task files the user agreed to run, and with which commands.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::storage::{load_trusted, project_key, user_file, write};
use crate::tasks::TaskFile;

const TRUST_FILE: &str = "tarefas-confiadas.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskTrust {
    Unknown,
    /// The user agreed to other commands of the same file.
    Changed,
    Trusted,
}

/// Fingerprints the user agreed to in `project`, by file.
pub fn trusted_tasks(project: &Path) -> BTreeMap<String, String> {
    trust_path()
        .map(|path| trusted_in(&path, project))
        .unwrap_or_default()
}

pub fn task_trust(trusted: &BTreeMap<String, String>, file: &TaskFile) -> TaskTrust {
    match trusted.get(&file.path) {
        Some(known) if *known == file.fingerprint => TaskTrust::Trusted,
        Some(_) => TaskTrust::Changed,
        None => TaskTrust::Unknown,
    }
}

pub fn trust_tasks(project: &Path, file: &TaskFile) -> Result<()> {
    trust_in(&trust_path()?, project, file)
}

fn trust_path() -> Result<PathBuf> {
    user_file(TRUST_FILE)
}

fn trusted_in(path: &Path, project: &Path) -> BTreeMap<String, String> {
    load_trusted(path)
        .ok()
        .and_then(|mut trusted| trusted.remove(&project_key(project)))
        .unwrap_or_default()
}

fn trust_in(path: &Path, project: &Path, file: &TaskFile) -> Result<()> {
    let mut trusted = load_trusted(path)?;
    trusted
        .entry(project_key(project))
        .or_default()
        .insert(file.path.clone(), file.fingerprint.clone());
    write(path, &serde_json::to_string_pretty(&trusted)?)
}

#[cfg(test)]
#[path = "task_trust_tests.rs"]
mod tests;
