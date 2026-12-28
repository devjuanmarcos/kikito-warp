//! The GitHub repositories a project folder holds.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use command::blocking::Command;
use url::Url;

use crate::github::run;

const GITHUB: &str = "github.com";
/// Folders below the project where a repository may start.
const MAX_DEPTH: usize = 2;
const SKIPPED_FOLDERS: [&str; 6] = ["node_modules", "target", "vendor", "dist", "build", "venv"];
const LOCAL_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Repository {
    pub host: String,
    pub owner: String,
    pub name: String,
}

impl fmt::Display for Repository {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.owner, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Reference {
    pub repository: Repository,
    pub number: u64,
}

impl Reference {
    /// `None` when `link` is not the address of a pull request, or of a page inside one.
    pub fn parse(link: &str) -> Option<Self> {
        let url = Url::parse(link.trim()).ok()?;
        if url.scheme() != "https" {
            return None;
        }
        let mut parts = url.path_segments()?;
        let (owner, name) = (parts.next()?, parts.next()?);
        if parts.next()? != "pull" {
            return None;
        }
        let number = parts.next()?.parse().ok().filter(|number| *number > 0)?;
        Some(Self {
            repository: repository(url.host_str()?, owner, name)?,
            number,
        })
    }

    pub fn url(&self) -> String {
        let Repository { host, owner, name } = &self.repository;
        format!("https://{host}/{owner}/{name}/pull/{}", self.number)
    }
}

fn repository(host: &str, owner: &str, name: &str) -> Option<Repository> {
    let valid = |part: &str| {
        !part.trim_matches('.').is_empty()
            && part
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
    };
    let name = name.strip_suffix(".git").unwrap_or(name);
    (valid(host) && valid(owner) && valid(name)).then(|| Repository {
        host: host.to_lowercase(),
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

/// `signed_in` tells the hosts of GitHub Enterprise apart from other services.
pub(crate) fn repositories(folder: &Path, signed_in: impl Fn(&str) -> bool) -> Vec<Repository> {
    let mut hosts = HashMap::new();
    let mut found: Vec<Repository> = Vec::new();
    for folder in repository_folders(folder) {
        let Some(address) = remote_address(&folder) else {
            continue;
        };
        let repository = parse_remote(&address, |alias| {
            hosts
                .entry(alias.to_owned())
                .or_insert_with(|| ssh_host(alias))
                .clone()
        });
        if let Some(repository) = repository
            && (repository.host == GITHUB
                || repository.host.ends_with(".ghe.com")
                || signed_in(&repository.host))
            && !found.iter().any(|known| {
                known.host == repository.host
                    && known
                        .to_string()
                        .eq_ignore_ascii_case(&repository.to_string())
            })
        {
            found.push(repository);
        }
    }
    found
}

fn repository_folders(project: &Path) -> Vec<PathBuf> {
    let mut folders = vec![project.to_path_buf()];
    let mut level = vec![project.to_path_buf()];
    for _ in 0..MAX_DEPTH {
        level = level.iter().flat_map(|folder| subfolders(folder)).collect();
        folders.extend(
            level
                .iter()
                .filter(|folder| folder.join(".git").exists())
                .cloned(),
        );
    }
    folders
}

fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIPPED_FOLDERS.contains(&name.as_ref())
        })
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    folders
}

fn remote_address(folder: &Path) -> Option<String> {
    let git = |arguments: &[&str]| {
        let mut command = Command::new("git");
        command.arg("-C").arg(folder).args(arguments);
        local(command)
    };
    git(&["remote", "get-url", "origin"]).or_else(|| {
        let remotes = git(&["remote"])?;
        git(&["remote", "get-url", remotes.lines().next()?])
    })
}

/// What `host` stands for in the user's SSH settings. Contacts no server.
fn ssh_host(host: &str) -> String {
    let mut command = Command::new("ssh");
    command.args(["-G", host]);
    local(command)
        .and_then(|settings| {
            settings
                .lines()
                .find_map(|line| line.strip_prefix("hostname "))
                .map(|name| name.trim().to_lowercase())
        })
        .unwrap_or_else(|| host.to_owned())
}

fn local(command: Command) -> Option<String> {
    let output = run(command, None, LOCAL_TIMEOUT).ok()?;
    let text = output.stdout.trim();
    (output.success && !text.is_empty()).then(|| text.to_owned())
}

fn parse_remote(address: &str, mut resolve: impl FnMut(&str) -> String) -> Option<Repository> {
    let address = address.trim();
    let (host, path, ssh) = match Url::parse(address) {
        Ok(url) if url.has_host() => (
            url.host_str()?.to_owned(),
            url.path().to_owned(),
            url.scheme().contains("ssh"),
        ),
        // The short form of SSH: git@host:owner/name.git
        _ => {
            let (host, path) = address.split_once(':')?;
            let host = host.rsplit('@').next()?;
            // One letter is a Windows drive.
            if host.len() < 2 || host.starts_with('-') || host.contains(['/', '\\']) {
                return None;
            }
            (host.to_owned(), path.to_owned(), true)
        }
    };
    let mut parts = path.trim_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let mut host = host.to_lowercase();
    if ssh && host != GITHUB && !host.starts_with('-') {
        host = resolve(&host);
    }
    // GitHub's SSH over the HTTPS port.
    if host == "ssh.github.com" {
        host = GITHUB.to_owned();
    }
    repository(&host, owner, name)
}

#[cfg(test)]
#[path = "remotes_tests.rs"]
mod tests;
