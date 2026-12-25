use std::path::Path;

use super::operations::{GitOperation, execute};
use super::{GitError, HeadState, LocalGitService};

const LIMIT: usize = 30;

/// Something that made a branch point to another commit, in this panel or in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchMovement {
    pub kind: &'static str,
    pub detail: String,
    /// Where the branch was before.
    pub before: String,
    pub time_ms: i64,
}

/// The movements of the current branch, newest first; empty outside any branch.
pub(crate) async fn read_movements(repository: &Path) -> Result<Vec<BranchMovement>, GitError> {
    let service = LocalGitService::open(repository).await?;
    let HeadState::Branch(branch) = service.status().await?.head else {
        return Ok(Vec::new());
    };
    let output = execute(
        service.root(),
        GitOperation::Movements {
            branch,
            // Each entry only says where the branch went, so the last one needs another below it.
            limit: LIMIT + 1,
        },
    )
    .await?;
    Ok(parse(&output))
}

/// Takes `branch` back to `before`. What is not committed stays, or Git refuses.
pub(crate) async fn go_back(
    repository: &Path,
    branch: &str,
    head: &str,
    before: &str,
) -> Result<(), GitError> {
    let service = LocalGitService::open(repository).await?;
    let status = service.status().await?;
    if status.head != HeadState::Branch(branch.to_owned())
        || status.head_oid.as_deref() != Some(head)
    {
        return Err(GitError::BranchMoved);
    }
    service
        .run(GitOperation::ResetKeep {
            commit: before.to_owned(),
        })
        .await
}

pub(super) fn parse(output: &str) -> Vec<BranchMovement> {
    let fields: Vec<&str> = output.split('\0').collect();
    let entries: Vec<&[&str]> = fields.chunks_exact(3).collect();
    entries
        .windows(2)
        .filter(|pair| pair[0][0] != pair[1][0])
        .map(|pair| {
            let (kind, detail) = describe(pair[0][2]);
            BranchMovement {
                kind,
                detail,
                before: pair[1][0].to_owned(),
                time_ms: seconds(pair[0][1]).unwrap_or_default() * 1000,
            }
        })
        .collect()
}

/// The time in `main@{1766000000}`.
fn seconds(selector: &str) -> Option<i64> {
    selector
        .rsplit_once("@{")?
        .1
        .strip_suffix('}')?
        .parse()
        .ok()
}

fn describe(message: &str) -> (&'static str, String) {
    let (action, detail) = message.split_once(": ").unwrap_or((message, ""));
    let (command, rest) = action.split_once(' ').unwrap_or((action, ""));
    let kind = match (command, rest) {
        ("commit", "(amend)") => "Commit refeito",
        ("commit", "(merge)") | ("merge", _) => "Merge",
        ("commit", "(cherry-pick)") | ("cherry-pick", _) => "Cherry-pick",
        ("commit", _) => "Commit",
        ("rebase", _) => "Rebase",
        ("pull", _) => "Pull",
        ("revert", _) => "Reversão",
        ("reset", _) => "Reset",
        _ => return ("Movimento", message.to_owned()),
    };
    let detail = match command {
        "merge" => rest.to_owned(),
        "pull" => String::new(),
        "reset" => match detail.strip_prefix("moving to ") {
            Some(target) => format!("para {}", short(target)),
            None => detail.to_owned(),
        },
        // "refs/heads/main onto 1234…"
        "rebase" => match detail.rsplit_once(" onto ") {
            Some((_, base)) => format!("sobre {}", short(base)),
            None => detail.to_owned(),
        },
        _ => detail.to_owned(),
    };
    (kind, detail)
}

fn short(revision: &str) -> &str {
    let is_commit = revision.len() >= 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit());
    if is_commit { &revision[..7] } else { revision }
}

#[cfg(test)]
#[path = "movements_tests.rs"]
mod tests;
