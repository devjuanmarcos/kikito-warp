use std::fs;
use std::path::{Path, PathBuf};

/// A settings folder of Claude Code. Each one has its own login and its own conversations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Account {
    pub name: String,
    pub claude: PathBuf,
}

/// Every account with conversations, the usual one first. People keep the others beside it, as in
/// `~/.claude-work`, or together in one folder, as in `~/.claude-profiles/work`. `default` is
/// always there, wherever it is.
pub fn accounts(home: &Path, default: &Path) -> Vec<Account> {
    let mut folders = Vec::new();
    for folder in folders_in(home) {
        if !file_name(&folder).starts_with(".claude") {
            continue;
        }
        if has_conversations(&folder) {
            folders.push(folder);
        } else {
            folders.extend(
                folders_in(&folder)
                    .into_iter()
                    .filter(|folder| has_conversations(folder)),
            );
        }
    }
    // The same folder may be written in more than one way, and would count twice.
    folders.retain(|folder| !is_same(folder, default));
    folders.push(default.to_path_buf());

    let mut accounts: Vec<Account> = folders
        .into_iter()
        .map(|claude| Account {
            name: name(&claude),
            claude,
        })
        .collect();
    accounts.sort_by_key(|account| (account.name != USUAL, account.name.to_lowercase()));
    accounts
}

const USUAL: &str = "Padrão";

fn name(claude: &Path) -> String {
    let folder = file_name(claude);
    let name = folder.strip_prefix(".claude").unwrap_or(&folder);
    match name.trim_start_matches(['-', '_', '.']) {
        "" => USUAL.to_owned(),
        name => name.to_owned(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn has_conversations(claude: &Path) -> bool {
    claude.join("projects").is_dir()
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn is_same(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        (Err(_), _) | (_, Err(_)) => left == right,
    }
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
