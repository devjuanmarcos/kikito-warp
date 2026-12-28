//! `~/.kikito/pull-requests.json`: which account reads each organization and which pull requests
//! are linked to each project. It stays out of the repositories, whose other readers have accounts
//! of their own, and holds no credential.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{Reference, Repository};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    /// Login by `host/owner`, in lower case.
    accounts: BTreeMap<String, String>,
    /// Addresses by project folder.
    links: BTreeMap<String, Vec<String>>,
}

pub fn default_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("pasta do usuário não encontrada")?;
    Ok(home.join(".kikito").join("pull-requests.json"))
}

/// When the file last changed, by this program or another.
pub fn changed_at(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

impl Store {
    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("{} não é um JSON válido", path.display())),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => {
                Err(error).with_context(|| format!("não foi possível ler {}", path.display()))
            }
        }
    }

    /// Loads, changes and saves. An unreadable file is an error, never overwritten.
    pub fn update<T>(path: &Path, change: impl FnOnce(&mut Self) -> T) -> Result<T> {
        let mut store = Self::load(path)?;
        let result = change(&mut store);
        store.save(path)?;
        Ok(result)
    }

    /// Writes through a sibling file so a reader never sees half a document.
    fn save(&self, path: &Path) -> Result<()> {
        let describe = || format!("não foi possível salvar {}", path.display());
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).with_context(describe)?;
        }
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&temporary, text).with_context(describe)?;
        fs::rename(&temporary, path)
            .inspect_err(|_| {
                let _ = fs::remove_file(&temporary);
            })
            .with_context(describe)
    }

    pub fn account(&self, repository: &Repository) -> Option<&str> {
        self.accounts
            .get(&owner_key(repository))
            .map(String::as_str)
    }

    /// Uses `login` for every repository of this owner.
    pub fn set_account(&mut self, repository: &Repository, login: &str) {
        self.accounts
            .insert(owner_key(repository), login.to_owned());
    }

    /// The pull requests linked to `project` or to a folder inside it, where an agent may work.
    pub fn links(&self, project: &Path) -> Vec<Reference> {
        let project = folder_key(project);
        let mut links = Vec::new();
        for link in self
            .links
            .iter()
            .filter(|(folder, _)| is_inside(folder, &project))
            .flat_map(|(_, links)| links)
            .filter_map(|link| Reference::parse(link))
        {
            if !links.contains(&link) {
                links.push(link);
            }
        }
        links
    }

    /// False when it was linked already.
    pub fn link(&mut self, project: &Path, reference: &Reference) -> bool {
        if self.links(project).contains(reference) {
            return false;
        }
        self.links
            .entry(folder_key(project))
            .or_default()
            .push(reference.url());
        true
    }

    /// False when it was not linked.
    pub fn unlink(&mut self, project: &Path, reference: &Reference) -> bool {
        let project = folder_key(project);
        let mut removed = false;
        for links in self
            .links
            .iter_mut()
            .filter(|(folder, _)| is_inside(folder, &project))
            .map(|(_, links)| links)
        {
            let before = links.len();
            links.retain(|link| Reference::parse(link).as_ref() != Some(reference));
            removed |= links.len() != before;
        }
        self.links.retain(|_, links| !links.is_empty());
        removed
    }
}

fn owner_key(repository: &Repository) -> String {
    format!("{}/{}", repository.host, repository.owner).to_lowercase()
}

/// The app and an agent may reach the same folder through different links.
fn folder_key(folder: &Path) -> String {
    let real = folder.canonicalize();
    let text = real.as_deref().unwrap_or(folder).to_string_lossy();
    let text = text.trim_start_matches(r"\\?\").replace('\\', "/");
    let text = text.trim_end_matches('/');
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

fn is_inside(folder: &str, project: &str) -> bool {
    folder
        .strip_prefix(project)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
