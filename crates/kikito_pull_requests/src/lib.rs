//! The GitHub pull requests of a Kikito project, read through the `gh` the user is signed in to.
//! The app's "Pull requests" panel and the Kikito MCP server share this crate.
//!
//! Nothing here writes to GitHub. With more than one account signed in, no request is made for an
//! organization until the user says which account it belongs to, and no other account is tried.

mod accounts;
mod github;
mod markdown;
mod pull_request;
mod remotes;
mod storage;
mod time;

use std::fmt;
use std::path::Path;
use std::sync::Mutex;

use accounts::{Account, Choice, choose, signed_in};
use github::Client;
pub use markdown::clean_markdown;
pub use pull_request::{
    Check, CheckOutcome, Checks, Comment, Conclusion, Detail, FileChange, Lifecycle, PullRequest,
    ReviewDecision, Situation, Thread,
};
pub use remotes::{Reference, Repository};
pub use storage::{Store, changed_at, default_path};
pub use time::ago;

/// Repositories asked about at the same time.
const PARALLEL_REQUESTS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    MissingGh,
    /// `gh` has no account signed in.
    SignedOut,
    Other(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingGh => formatter.write_str(
                "o GitHub CLI (gh) não está instalado. Instale em https://cli.github.com e entre \
                 com gh auth login.",
            ),
            Self::SignedOut => {
                formatter.write_str("nenhuma conta do GitHub no gh. Entre com gh auth login.")
            }
            Self::Other(message) => formatter.write_str(message),
        }
    }
}

/// What GitHub said to one account.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer<T> {
    /// The user still has to say which account this owner belongs to.
    ChooseAccount,
    Ready {
        login: String,
        value: T,
        /// Why `value` could not be refreshed.
        problem: Option<String>,
    },
    Failed {
        login: Option<String>,
        message: String,
    },
}

impl<T> Answer<T> {
    pub fn map<U>(self, change: impl FnOnce(T) -> U) -> Answer<U> {
        match self {
            Self::ChooseAccount => Answer::ChooseAccount,
            Self::Ready {
                login,
                value,
                problem,
            } => Answer::Ready {
                login,
                value: change(value),
                problem,
            },
            Self::Failed { login, message } => Answer::Failed { login, message },
        }
    }
}

impl<T: Clone> Answer<T> {
    /// Keeps the last good value when only the refresh failed.
    pub fn or_previous(&mut self, previous: &Self) {
        let Self::Failed {
            login: Some(login),
            message,
        } = self
        else {
            return;
        };
        if let Self::Ready {
            login: known,
            value,
            ..
        } = previous
            && known == login
        {
            *self = Self::Ready {
                login: login.clone(),
                value: value.clone(),
                problem: Some(message.clone()),
            };
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenPullRequests {
    /// Open in the repository, which may be more than the ones in `pull_requests`.
    pub total: u64,
    pub pull_requests: Vec<PullRequest>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepositoryEntry {
    pub repository: Repository,
    /// Accounts signed in to its host.
    pub logins: Vec<String>,
    pub answer: Answer<OpenPullRequests>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkedEntry {
    pub reference: Reference,
    pub logins: Vec<String>,
    pub answer: Answer<PullRequest>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub repositories: Vec<RepositoryEntry>,
    /// Every pull request the user or an agent linked to the project.
    pub links: Vec<Reference>,
    /// The linked ones that are not in `repositories`.
    pub linked: Vec<LinkedEntry>,
}

impl Overview {
    /// Shows what `previous` had where this reading failed.
    pub fn keep_from(&mut self, previous: &Self) {
        for entry in &mut self.repositories {
            if let Some(old) = previous
                .repositories
                .iter()
                .find(|old| old.repository == entry.repository)
            {
                entry.answer.or_previous(&old.answer);
            }
        }
        for entry in &mut self.linked {
            if let Some(old) = previous
                .linked
                .iter()
                .find(|old| old.reference == entry.reference)
            {
                entry.answer.or_previous(&old.answer);
            }
        }
    }
}

/// Everything about the pull requests of the project in `folder`. Blocks on the network.
pub fn overview(folder: &Path, store: &Store) -> Result<Overview, Failure> {
    let accounts = accounts()?;
    let repositories = remotes::repositories(folder, |host| {
        accounts.iter().any(|account| account.host == host)
    });
    let client = Client::default();
    let repositories = in_parallel(&repositories, |repository| {
        let (logins, answer) = answer(repository, &accounts, store, |account| {
            client.open_pull_requests(account, repository)
        });
        RepositoryEntry {
            repository: repository.clone(),
            logins,
            answer,
        }
    });
    let links = store.links(folder);
    let elsewhere: Vec<Reference> = links
        .iter()
        .filter(|link| !is_listed(link, &repositories))
        .cloned()
        .collect();
    let linked = in_parallel(&elsewhere, |reference| {
        let (logins, answer) = answer(&reference.repository, &accounts, store, |account| {
            client.pull_request(account, reference)
        });
        LinkedEntry {
            reference: reference.clone(),
            logins,
            answer,
        }
    });
    Ok(Overview {
        repositories,
        links,
        linked,
    })
}

/// The conversation, checks and files of one pull request. Blocks on the network.
pub fn detail(reference: &Reference, store: &Store) -> Result<Answer<Detail>, Failure> {
    let accounts = accounts()?;
    let client = Client::default();
    Ok(answer(&reference.repository, &accounts, store, |account| {
        client.detail(account, reference)
    })
    .1)
}

fn accounts() -> Result<Vec<Account>, Failure> {
    github::find_gh()?;
    match signed_in() {
        Ok(accounts) if accounts.is_empty() => Err(Failure::SignedOut),
        Ok(accounts) => Ok(accounts),
        Err(error) => Err(Failure::Other(format!("{error:#}"))),
    }
}

fn answer<T>(
    repository: &Repository,
    accounts: &[Account],
    store: &Store,
    ask: impl FnOnce(&Account) -> Result<T, String>,
) -> (Vec<String>, Answer<T>) {
    let logins: Vec<String> = accounts
        .iter()
        .filter(|account| account.host == repository.host)
        .map(|account| account.login.clone())
        .collect();
    let answer = match choose(repository, &logins, store.account(repository)) {
        Choice::Ask => Answer::ChooseAccount,
        Choice::NoAccount => Answer::Failed {
            login: None,
            message: format!(
                "Nenhuma conta do gh em {host}. Entre com gh auth login --hostname {host}.",
                host = repository.host
            ),
        },
        Choice::Use(login) => {
            let account = Account {
                host: repository.host.clone(),
                login: login.clone(),
            };
            match ask(&account) {
                Ok(value) => Answer::Ready {
                    login,
                    value,
                    problem: None,
                },
                Err(message) => Answer::Failed {
                    login: Some(login),
                    message,
                },
            }
        }
    };
    (logins, answer)
}

fn is_listed(link: &Reference, repositories: &[RepositoryEntry]) -> bool {
    repositories.iter().any(|entry| {
        let Answer::Ready { value, .. } = &entry.answer else {
            return false;
        };
        entry.repository == link.repository
            && value
                .pull_requests
                .iter()
                .any(|pull_request| pull_request.reference.number == link.number)
    })
}

/// Results come in the order of `items`.
fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = Mutex::new(items.iter().enumerate());
    let results = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..items.len().min(PARALLEL_REQUESTS) {
            scope.spawn(|| {
                loop {
                    let item = next.lock().unwrap().next();
                    let Some((position, item)) = item else {
                        return;
                    };
                    let result = work(item);
                    results.lock().unwrap().push((position, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(position, _)| *position);
    results.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
