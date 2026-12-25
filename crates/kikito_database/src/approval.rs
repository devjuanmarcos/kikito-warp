//! Which connections the user agreed to use. Nothing here holds a password.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::connection::{Connection, Tls};

const KIKITO_DIR: &str = ".kikito";
const FILE: &str = "bancos.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Approval {
    /// Whether agents may read this database too.
    pub agents: bool,
}

#[derive(Serialize, Deserialize)]
struct Record {
    fingerprint: String,
    #[serde(default)]
    agents: bool,
}

/// By project folder and connection id.
type Records = BTreeMap<String, BTreeMap<String, Record>>;

/// The user's answer for this exact address; changing the address asks again.
pub fn approval(project: &Path, connection: &Connection) -> Option<Approval> {
    approval_in(&path().ok()?, project, connection)
}

pub fn approve(project: &Path, connection: &Connection, approval: Approval) -> Result<()> {
    approve_in(&path()?, project, connection, approval)
}

pub fn forget(project: &Path, connection: &Connection) -> Result<()> {
    forget_in(&path()?, project, connection)
}

fn approval_in(path: &Path, project: &Path, connection: &Connection) -> Option<Approval> {
    let records = load(path).ok()?;
    let record = records.get(&project_key(project))?.get(&connection.id())?;
    (record.fingerprint == fingerprint(connection)).then_some(Approval {
        agents: record.agents,
    })
}

fn approve_in(
    path: &Path,
    project: &Path,
    connection: &Connection,
    approval: Approval,
) -> Result<()> {
    let mut records = load(path)?;
    records.entry(project_key(project)).or_default().insert(
        connection.id(),
        Record {
            fingerprint: fingerprint(connection),
            agents: approval.agents,
        },
    );
    save(path, &records)
}

fn forget_in(path: &Path, project: &Path, connection: &Connection) -> Result<()> {
    let mut records = load(path)?;
    let key = project_key(project);
    if let Some(known) = records.get_mut(&key) {
        known.remove(&connection.id());
        if known.is_empty() {
            records.remove(&key);
        }
    }
    save(path, &records)
}

fn path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("pasta do usuário não encontrada")?;
    Ok(home.join(KIKITO_DIR).join(FILE))
}

fn project_key(project: &Path) -> String {
    fs::canonicalize(project)
        .unwrap_or_else(|_| project.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn fingerprint(connection: &Connection) -> String {
    let address = (
        connection.engine.label(),
        &connection.host,
        connection.port,
        &connection.user,
        &connection.database,
        connection.tls == Tls::Verified,
    );
    let text = serde_json::to_string(&address).unwrap_or_default();
    hex::encode(Sha256::digest(text))
}

fn load(path: &Path) -> Result<Records> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("{} não é um JSON válido", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Records::default()),
        Err(error) => {
            Err(error).with_context(|| format!("não foi possível ler {}", path.display()))
        }
    }
}

/// Writes through a sibling file so a reader never sees half a document.
fn save(path: &Path, records: &Records) -> Result<()> {
    let describe = || format!("não foi possível salvar {}", path.display());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(describe)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_string_pretty(records)?).with_context(describe)?;
    fs::rename(&temporary, path)
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
        .with_context(describe)
}

#[cfg(test)]
#[path = "approval_tests.rs"]
mod tests;
