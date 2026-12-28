//! Questions to GitHub through `gh`, always as the account that was chosen for them.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use command::blocking::Command;
use instant::Instant;
use serde_json::{Value, json};

use crate::accounts::Account;
use crate::pull_request::{DETAIL_QUERY, LIST_QUERY, PULL_REQUEST_QUERY, SUMMARY_FIELDS};
use crate::{Detail, Failure, OpenPullRequests, PullRequest, Reference, Repository};

const TIMEOUT: Duration = Duration::from_secs(45);
/// Variables that would make `gh` answer as someone else.
const TOKEN_VARIABLES: [&str; 5] = [
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GH_HOST",
];

pub(crate) struct Finished {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs `command`, ending it after `timeout`.
pub(crate) fn run(
    mut command: Command,
    input: Option<&str>,
    timeout: Duration,
) -> std::io::Result<Finished> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // A program that ended early says why in its own output.
        let _ = stdin.write_all(input.as_bytes());
    }
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(20));
    };
    Ok(Finished {
        success: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

fn collect(output: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut output) = output {
            let _ = output.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// `gh` from the PATH or from where its installers put it: a Mac app does not get the PATH of the
/// user's shell.
pub(crate) fn find_gh() -> Result<OsString, Failure> {
    let name = if cfg!(windows) { "gh.exe" } else { "gh" };
    let installed: &[&str] = if cfg!(windows) {
        &[r"C:\Program Files\GitHub CLI"]
    } else {
        &["/opt/homebrew/bin", "/usr/local/bin"]
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(installed.iter().map(PathBuf::from))
        .map(|folder| folder.join(name))
        .find(|program| Path::is_file(program))
        .map(PathBuf::into_os_string)
        .ok_or(Failure::MissingGh)
}

fn gh(arguments: &[&str]) -> Result<Command, String> {
    let mut command = Command::new(find_gh().map_err(|error| error.to_string())?);
    command.args(arguments);
    for variable in TOKEN_VARIABLES {
        command.env_remove(variable);
    }
    command
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env_remove("GH_DEBUG");
    Ok(command)
}

#[derive(Default)]
pub(crate) struct Client {
    tokens: Mutex<BTreeMap<Account, Result<String, String>>>,
}

impl Client {
    pub(crate) fn open_pull_requests(
        &self,
        account: &Account,
        repository: &Repository,
    ) -> Result<OpenPullRequests, String> {
        let query = format!("{LIST_QUERY}{SUMMARY_FIELDS}");
        let data = self.ask(account, repository, &query, json!({}))?;
        let list = &data["pullRequests"];
        Ok(OpenPullRequests {
            total: list["totalCount"].as_u64().unwrap_or_default(),
            pull_requests: list["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|node| PullRequest::read(repository, node))
                .collect(),
        })
    }

    pub(crate) fn pull_request(
        &self,
        account: &Account,
        reference: &Reference,
    ) -> Result<PullRequest, String> {
        let query = format!("{PULL_REQUEST_QUERY}{SUMMARY_FIELDS}");
        let node = self.ask_about(account, reference, &query)?;
        PullRequest::read(&reference.repository, &node).ok_or_else(unexpected)
    }

    pub(crate) fn detail(
        &self,
        account: &Account,
        reference: &Reference,
    ) -> Result<Detail, String> {
        let query = format!("{DETAIL_QUERY}{SUMMARY_FIELDS}");
        let node = self.ask_about(account, reference, &query)?;
        Detail::read(&reference.repository, &node).ok_or_else(unexpected)
    }

    fn ask_about(
        &self,
        account: &Account,
        reference: &Reference,
        query: &str,
    ) -> Result<Value, String> {
        let mut data = self.ask(
            account,
            &reference.repository,
            query,
            json!({ "number": reference.number }),
        )?;
        let node = take(&mut data, "/pullRequest");
        if node.is_null() {
            return Err(format!(
                "{} não tem o pull request #{}.",
                reference.repository, reference.number
            ));
        }
        Ok(node)
    }

    /// The `repository` of the answer.
    fn ask(
        &self,
        account: &Account,
        repository: &Repository,
        query: &str,
        mut variables: Value,
    ) -> Result<Value, String> {
        let token = self.token(account)?;
        variables["owner"] = json!(repository.owner);
        variables["name"] = json!(repository.name);
        let mut command = gh(&[
            "api",
            "graphql",
            "--hostname",
            &account.host,
            "--input",
            "-",
        ])?;
        command
            .env("GH_TOKEN", &token)
            .env("GH_ENTERPRISE_TOKEN", &token);
        let body = json!({ "query": query, "variables": variables }).to_string();
        let finished = run(command, Some(&body), TIMEOUT).map_err(|error| describe(&error))?;
        read_answer(&finished, account, repository)
    }

    fn token(&self, account: &Account) -> Result<String, String> {
        let mut tokens = self.tokens.lock().unwrap();
        tokens
            .entry(account.clone())
            .or_insert_with(|| {
                let command = gh(&[
                    "auth",
                    "token",
                    "--hostname",
                    &account.host,
                    "--user",
                    &account.login,
                ])?;
                let finished = run(command, None, TIMEOUT).map_err(|error| describe(&error))?;
                let token = finished.stdout.trim();
                if finished.success && !token.is_empty() {
                    Ok(token.to_owned())
                } else if finished.stderr.contains("unknown flag") {
                    Err(
                        "O gh instalado é antigo. Atualize para a versão 2.40 ou mais nova."
                            .to_owned(),
                    )
                } else {
                    Err(sign_in_again(account))
                }
            })
            .clone()
    }
}

fn read_answer(
    finished: &Finished,
    account: &Account,
    repository: &Repository,
) -> Result<Value, String> {
    let mut answer: Value = serde_json::from_str(&finished.stdout).unwrap_or_default();
    let data = take(&mut answer, "/data/repository");
    // GitHub may refuse one field and still answer the others.
    if !data.is_null() {
        return Ok(data);
    }
    let error = &answer["errors"][0];
    let message = error["message"]
        .as_str()
        .or_else(|| answer["message"].as_str())
        .unwrap_or_else(|| finished.stderr.trim());
    Err(explain(
        error["type"].as_str().unwrap_or_default(),
        message,
        account,
        repository,
    ))
}

fn take(value: &mut Value, pointer: &str) -> Value {
    value
        .pointer_mut(pointer)
        .map(Value::take)
        .unwrap_or_default()
}

fn explain(kind: &str, message: &str, account: &Account, repository: &Repository) -> String {
    let login = &account.login;
    let lower = message.to_lowercase();
    if kind == "NOT_FOUND" {
        format!("A conta {login} não tem acesso a {repository}, ou ele não existe.")
    } else if lower.contains("saml") {
        format!(
            "A organização {} exige entrar pelo SSO dela. Rode gh auth refresh com a conta {login}.",
            repository.owner
        )
    } else if lower.contains("bad credentials") || lower.contains("http 401") {
        sign_in_again(account)
    } else if kind == "RATE_LIMITED" || lower.contains("rate limit") {
        format!("O GitHub limitou as consultas da conta {login}. Tente de novo em alguns minutos.")
    } else if message.is_empty() {
        unexpected()
    } else {
        let first = message.lines().next().unwrap_or_default();
        format!("O GitHub respondeu: {first}")
    }
}

fn sign_in_again(account: &Account) -> String {
    format!(
        "A conta {} precisa entrar de novo: gh auth login --hostname {}.",
        account.login, account.host
    )
}

fn describe(error: &std::io::Error) -> String {
    if error.kind() == ErrorKind::TimedOut {
        "O GitHub demorou demais para responder.".to_owned()
    } else {
        format!("Não consegui rodar o gh: {error}")
    }
}

fn unexpected() -> String {
    "O GitHub respondeu de um jeito que o Kikito não entende.".to_owned()
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
