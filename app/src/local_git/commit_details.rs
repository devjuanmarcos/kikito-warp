use std::path::Path;

use super::operations::{GitOperation, execute, validate_reference};
use super::{GitError, LocalGitService};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitCommitDetails {
    pub message: String,
    pub files: usize,
    pub insertions: usize,
    pub deletions: usize,
}

pub(crate) async fn read_commit_details(
    repository: &Path,
    commit: &str,
) -> Result<GitCommitDetails, GitError> {
    validate_reference(commit)?;
    let service = LocalGitService::open(repository).await?;
    let resolved = execute(
        service.root(),
        GitOperation::CommitParents {
            commit: commit.to_owned(),
        },
    )
    .await?;
    let commit = resolved
        .split_whitespace()
        .next()
        .ok_or(GitError::InvalidOutput)?
        .to_owned();
    let message = execute(
        service.root(),
        GitOperation::CommitMessage {
            commit: commit.clone(),
        },
    )
    .await?;
    let numstat = execute(service.root(), GitOperation::CommitNumstat { commit }).await?;
    let (files, insertions, deletions) = parse_numstat(&numstat)?;
    Ok(GitCommitDetails {
        message: message.trim_end_matches(['\r', '\n']).to_owned(),
        files,
        insertions,
        deletions,
    })
}

fn parse_numstat(output: &str) -> Result<(usize, usize, usize), GitError> {
    let mut records = output.split_terminator('\0');
    let (mut files, mut insertions, mut deletions) = (0usize, 0usize, 0usize);
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, '\t');
        let added = fields.next().ok_or(GitError::InvalidOutput)?;
        let removed = fields.next().ok_or(GitError::InvalidOutput)?;
        let path = fields.next().ok_or(GitError::InvalidOutput)?;
        if path.is_empty() {
            for _ in 0..2 {
                if records.next().is_none_or(str::is_empty) {
                    return Err(GitError::InvalidOutput);
                }
            }
        }
        let count = |value: &str| {
            if value == "-" {
                Ok(0)
            } else {
                value.parse::<usize>().map_err(|_| GitError::InvalidOutput)
            }
        };
        files = files.checked_add(1).ok_or(GitError::InvalidOutput)?;
        insertions = insertions
            .checked_add(count(added)?)
            .ok_or(GitError::InvalidOutput)?;
        deletions = deletions
            .checked_add(count(removed)?)
            .ok_or(GitError::InvalidOutput)?;
    }
    Ok((files, insertions, deletions))
}

#[cfg(test)]
#[path = "commit_details_tests.rs"]
mod tests;
