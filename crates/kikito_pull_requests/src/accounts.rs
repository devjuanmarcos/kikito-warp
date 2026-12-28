//! The accounts signed in to `gh`, read from its file: `gh auth status` would contact GitHub with
//! every one of them.

use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde_yaml::Value;

use crate::Repository;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Account {
    pub(crate) host: String,
    pub(crate) login: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    Use(String),
    Ask,
    NoAccount,
}

pub(crate) fn choose(repository: &Repository, logins: &[String], saved: Option<&str>) -> Choice {
    let same = |wanted: &str| {
        logins
            .iter()
            .find(|login| login.eq_ignore_ascii_case(wanted))
            .cloned()
    };
    match logins {
        [] => Choice::NoAccount,
        [only] => Choice::Use(only.clone()),
        _ => saved
            .and_then(same)
            .or_else(|| same(&repository.owner))
            .map_or(Choice::Ask, Choice::Use),
    }
}

pub(crate) fn signed_in() -> Result<Vec<Account>> {
    let Some(path) = hosts_file() else {
        return Ok(Vec::new());
    };
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text).with_context(|| format!("não consegui ler {}", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).with_context(|| format!("não consegui ler {}", path.display())),
    }
}

/// Where `gh` keeps it, in the order `gh` looks.
fn hosts_file() -> Option<PathBuf> {
    let folder = |name: &str| {
        env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let config = folder("GH_CONFIG_DIR")
        .or_else(|| Some(folder("XDG_CONFIG_HOME")?.join("gh")))
        .or_else(|| {
            cfg!(windows)
                .then(|| folder("AppData"))
                .flatten()
                .map(|folder| folder.join("GitHub CLI"))
        })
        .or_else(|| Some(dirs::home_dir()?.join(".config").join("gh")))?;
    Some(config.join("hosts.yml"))
}

fn parse(text: &str) -> Result<Vec<Account>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let hosts: Value = serde_yaml::from_str(text)?;
    let mut accounts = Vec::new();
    for (host, settings) in hosts.as_mapping().into_iter().flatten() {
        let Some(host) = host.as_str() else {
            continue;
        };
        let users = settings.get("users").and_then(Value::as_mapping);
        let logins = users
            .into_iter()
            .flatten()
            .filter_map(|(login, _)| login.as_str())
            // Before gh 2.40 there was a single account by host.
            .chain(settings.get("user").and_then(Value::as_str));
        for login in logins {
            let account = Account {
                host: host.to_lowercase(),
                login: login.to_owned(),
            };
            if !accounts.contains(&account) {
                accounts.push(account);
            }
        }
    }
    Ok(accounts)
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
