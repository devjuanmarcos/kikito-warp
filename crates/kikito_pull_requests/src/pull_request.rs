//! What GitHub tells about a pull request, and what it means for merging it.

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::{Reference, Repository};

pub(crate) const LIST_QUERY: &str = "
query($owner: String!, $name: String!) {
  repository(owner: $owner, name: $name) {
    pullRequests(states: OPEN, first: 50, orderBy: {field: UPDATED_AT, direction: DESC}) {
      totalCount
      nodes { ...summary }
    }
  }
}";

pub(crate) const PULL_REQUEST_QUERY: &str = "
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) { pullRequest(number: $number) { ...summary } }
}";

pub(crate) const DETAIL_QUERY: &str = "
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      ...summary
      body
      comments(last: 50) { totalCount nodes { author { login } body createdAt isMinimized } }
      reviews(last: 50) { totalCount nodes { author { login } body state submittedAt } }
      threads: reviewThreads(first: 100) {
        totalCount
        nodes {
          isResolved
          isOutdated
          path
          line
          originalLine
          comments(first: 30) { totalCount nodes { author { login } body createdAt } }
        }
      }
      files(first: 100) { nodes { path additions deletions } }
      head: commits(last: 1) {
        nodes {
          commit {
            statusCheckRollup {
              contexts(first: 100) {
                nodes {
                  __typename
                  ... on CheckRun {
                    name
                    status
                    conclusion
                    detailsUrl
                    checkSuite { workflowRun { workflow { name } } }
                  }
                  ... on StatusContext { context state targetUrl }
                }
              }
            }
          }
        }
      }
    }
  }
}";

pub(crate) const SUMMARY_FIELDS: &str = "
fragment summary on PullRequest {
  number
  title
  state
  isDraft
  author { login }
  headRefName
  baseRefName
  additions
  deletions
  changedFiles
  mergeable
  reviewDecision
  updatedAt
  createdAt
  reviewThreads(first: 100) { nodes { isResolved } }
  commits(last: 1) {
    totalCount
    nodes {
      commit {
        statusCheckRollup {
          contexts(first: 1) {
            checkRunCountsByState { state count }
            statusContextCountsByState { state count }
          }
        }
      }
    }
  }
}";

const UNKNOWN_AUTHOR: &str = "conta removida";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Open,
    Merged,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    Required,
    /// The repository asks for no review.
    NotNeeded,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: u64,
    pub failed: u64,
    pub running: u64,
}

impl Checks {
    pub fn total(self) -> u64 {
        self.passed + self.failed + self.running
    }

    fn count(&mut self, outcome: CheckOutcome, amount: u64) {
        match outcome {
            CheckOutcome::Passed | CheckOutcome::Skipped => self.passed += amount,
            CheckOutcome::Failed => self.failed += amount,
            CheckOutcome::Running => self.running += amount,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckOutcome {
    Failed,
    Running,
    Passed,
    Skipped,
}

impl CheckOutcome {
    /// Reads a conclusion, a status or a state, whose names never clash.
    fn read(name: &str) -> Self {
        match name {
            "SUCCESS" | "COMPLETED" => Self::Passed,
            "NEUTRAL" | "SKIPPED" => Self::Skipped,
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "STARTUP_FAILURE"
            | "ACTION_REQUIRED" => Self::Failed,
            _ => Self::Running,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Failed => "falhou",
            Self::Running => "rodando",
            Self::Passed => "passou",
            Self::Skipped => "pulado",
        }
    }
}

/// The first thing that stands between a pull request and its merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situation {
    Merged,
    Closed,
    Draft { failed: u64 },
    Conflict,
    ChecksFailed(Checks),
    ChecksRunning(Checks),
    OpenThreads(u64),
    ChangesRequested,
    AwaitingReview,
    Ready,
}

impl Situation {
    pub fn label(self) -> String {
        match self {
            Self::Merged => "Juntado".to_owned(),
            Self::Closed => "Fechado sem juntar".to_owned(),
            Self::Draft { failed: 0 } => "Rascunho".to_owned(),
            Self::Draft { .. } => "Rascunho · CI falhou".to_owned(),
            Self::Conflict => "Conflito com a branch de destino".to_owned(),
            Self::ChecksFailed(checks) => {
                format!(
                    "CI falhou em {} de {} checks",
                    checks.failed,
                    checks.total()
                )
            }
            Self::ChecksRunning(checks) => {
                format!("CI rodando · {} de {}", checks.passed, checks.total())
            }
            Self::OpenThreads(1) => "1 comentário sem resolver".to_owned(),
            Self::OpenThreads(count) => format!("{count} comentários sem resolver"),
            Self::ChangesRequested => "Mudanças pedidas na revisão".to_owned(),
            Self::AwaitingReview => "Aguardando revisão".to_owned(),
            Self::Ready => "Pronto para juntar".to_owned(),
        }
    }

    /// Whether the author has something to do now.
    pub fn needs_author(self) -> bool {
        match self {
            Self::Conflict
            | Self::ChecksFailed(_)
            | Self::OpenThreads(_)
            | Self::ChangesRequested => true,
            Self::Merged
            | Self::Closed
            | Self::Draft { .. }
            | Self::ChecksRunning(_)
            | Self::AwaitingReview
            | Self::Ready => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PullRequest {
    pub reference: Reference,
    pub title: String,
    pub author: String,
    pub lifecycle: Lifecycle,
    pub draft: bool,
    pub head: String,
    pub base: String,
    pub additions: u64,
    pub deletions: u64,
    pub files: u64,
    pub commits: u64,
    pub conflict: bool,
    pub review: ReviewDecision,
    pub checks: Checks,
    pub open_threads: u64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl PullRequest {
    pub(crate) fn read(repository: &Repository, node: &Value) -> Option<Self> {
        let count = |name: &str| node[name].as_u64().unwrap_or_default();
        let contexts = &node["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"];
        let mut checks = Checks::default();
        for list in ["checkRunCountsByState", "statusContextCountsByState"] {
            for entry in items(&contexts[list]) {
                let outcome = CheckOutcome::read(entry["state"].as_str().unwrap_or_default());
                checks.count(outcome, entry["count"].as_u64().unwrap_or_default());
            }
        }
        Some(Self {
            reference: Reference {
                repository: repository.clone(),
                number: node["number"].as_u64()?,
            },
            title: text(&node["title"]),
            author: author(node),
            lifecycle: match node["state"].as_str()? {
                "MERGED" => Lifecycle::Merged,
                "CLOSED" => Lifecycle::Closed,
                _ => Lifecycle::Open,
            },
            draft: node["isDraft"].as_bool().unwrap_or_default(),
            head: text(&node["headRefName"]),
            base: text(&node["baseRefName"]),
            additions: count("additions"),
            deletions: count("deletions"),
            files: count("changedFiles"),
            commits: node["commits"]["totalCount"].as_u64().unwrap_or_default(),
            conflict: node["mergeable"] == "CONFLICTING",
            review: match node["reviewDecision"].as_str() {
                Some("APPROVED") => ReviewDecision::Approved,
                Some("CHANGES_REQUESTED") => ReviewDecision::ChangesRequested,
                Some("REVIEW_REQUIRED") => ReviewDecision::Required,
                _ => ReviewDecision::NotNeeded,
            },
            checks,
            open_threads: items(&node["reviewThreads"]["nodes"])
                .filter(|thread| thread["isResolved"] == false)
                .count() as u64,
            created_at: moment(&node["createdAt"])?,
            updated_at: moment(&node["updatedAt"])?,
        })
    }

    pub fn situation(&self) -> Situation {
        match self.lifecycle {
            Lifecycle::Merged => return Situation::Merged,
            Lifecycle::Closed => return Situation::Closed,
            Lifecycle::Open => {}
        }
        if self.draft {
            Situation::Draft {
                failed: self.checks.failed,
            }
        } else if self.conflict {
            Situation::Conflict
        } else if self.checks.failed > 0 {
            Situation::ChecksFailed(self.checks)
        } else if self.checks.running > 0 {
            Situation::ChecksRunning(self.checks)
        } else if self.open_threads > 0 {
            Situation::OpenThreads(self.open_threads)
        } else {
            match self.review {
                ReviewDecision::ChangesRequested => Situation::ChangesRequested,
                ReviewDecision::Required => Situation::AwaitingReview,
                ReviewDecision::Approved | ReviewDecision::NotNeeded => Situation::Ready,
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: String,
    /// The workflow of GitHub Actions it runs in.
    pub workflow: Option<String>,
    pub outcome: CheckOutcome,
    pub url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conclusion {
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub author: String,
    pub body: String,
    pub at: DateTime<Utc>,
    /// Set when it closes a review.
    pub conclusion: Option<Conclusion>,
}

/// A conversation about a line of the changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub path: String,
    pub line: Option<u64>,
    pub resolved: bool,
    /// The line changed after the first comment.
    pub outdated: bool,
    pub comments: Vec<Comment>,
    /// Comments in it, which may be more than the ones in `comments`.
    pub total: u64,
}

impl Thread {
    pub fn place(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{line}", self.path),
            None => self.path.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileChange {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub summary: PullRequest,
    pub body: String,
    /// The open ones first.
    pub threads: Vec<Thread>,
    /// Comments and reviews, the newest first.
    pub comments: Vec<Comment>,
    /// The ones that failed first.
    pub checks: Vec<Check>,
    pub files: Vec<FileChange>,
}

impl Detail {
    pub(crate) fn read(repository: &Repository, node: &Value) -> Option<Self> {
        let mut threads: Vec<Thread> = items(&node["threads"]["nodes"]).map(thread).collect();
        threads.sort_by_key(|thread| thread.resolved);
        let mut comments: Vec<Comment> = items(&node["comments"]["nodes"])
            .filter(|comment| comment["isMinimized"] != true)
            .filter_map(comment)
            .chain(items(&node["reviews"]["nodes"]).filter_map(review))
            .collect();
        comments.sort_by_key(|comment| std::cmp::Reverse(comment.at));
        let head = &node["head"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"];
        let mut checks: Vec<Check> = items(head).map(check).collect();
        checks.sort_by(|a, b| (a.outcome, &a.name).cmp(&(b.outcome, &b.name)));
        Some(Self {
            summary: PullRequest::read(repository, node)?,
            body: text(&node["body"]),
            threads,
            comments,
            checks,
            files: items(&node["files"]["nodes"])
                .map(|file| FileChange {
                    path: text(&file["path"]),
                    additions: file["additions"].as_u64().unwrap_or_default(),
                    deletions: file["deletions"].as_u64().unwrap_or_default(),
                })
                .collect(),
        })
    }
}

fn thread(node: &Value) -> Thread {
    Thread {
        path: text(&node["path"]),
        line: node["line"].as_u64().or(node["originalLine"].as_u64()),
        resolved: node["isResolved"] == true,
        outdated: node["isOutdated"] == true,
        comments: items(&node["comments"]["nodes"])
            .filter_map(comment)
            .collect(),
        total: node["comments"]["totalCount"].as_u64().unwrap_or_default(),
    }
}

fn comment(node: &Value) -> Option<Comment> {
    Some(Comment {
        author: author(node),
        body: text(&node["body"]),
        at: moment(&node["createdAt"])?,
        conclusion: None,
    })
}

/// `None` for a review not sent yet, and for one that only groups comments made on lines.
fn review(node: &Value) -> Option<Comment> {
    let body = text(&node["body"]);
    let conclusion = match node["state"].as_str()? {
        "APPROVED" => Conclusion::Approved,
        "CHANGES_REQUESTED" => Conclusion::ChangesRequested,
        "DISMISSED" => Conclusion::Dismissed,
        "COMMENTED" if !body.trim().is_empty() => Conclusion::Commented,
        _ => return None,
    };
    Some(Comment {
        author: author(node),
        body,
        at: moment(&node["submittedAt"])?,
        conclusion: Some(conclusion),
    })
}

fn check(node: &Value) -> Check {
    if node["__typename"] == "StatusContext" {
        return Check {
            name: text(&node["context"]),
            workflow: None,
            outcome: CheckOutcome::read(node["state"].as_str().unwrap_or_default()),
            url: link(&node["targetUrl"]),
        };
    }
    let outcome = node["conclusion"]
        .as_str()
        .filter(|_| node["status"] == "COMPLETED")
        .unwrap_or("PENDING");
    Check {
        name: text(&node["name"]),
        workflow: node["checkSuite"]["workflowRun"]["workflow"]["name"]
            .as_str()
            .map(str::to_owned),
        outcome: CheckOutcome::read(outcome),
        url: link(&node["detailsUrl"]),
    }
}

/// Any app may set the address of a check, so only web pages are kept.
fn link(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
        .map(str::to_owned)
}

fn author(node: &Value) -> String {
    node["author"]["login"]
        .as_str()
        .unwrap_or(UNKNOWN_AUTHOR)
        .to_owned()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn moment(value: &Value) -> Option<DateTime<Utc>> {
    value.as_str()?.parse().ok()
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[cfg(test)]
#[path = "pull_request_tests.rs"]
mod tests;
