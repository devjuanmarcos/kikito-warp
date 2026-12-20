use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::operations::{GitOperation, execute, execute_bytes, validate_path, validate_reference};
use super::{GitError, HeadState, LocalGitService};

#[derive(Debug, Clone, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub enum GitDiffComparison {
    Staged,
    WorkingTree,
    Untracked,
    Commit(String),
    Revisions { before: String, after: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitFileContents {
    pub bytes: Vec<u8>,
    pub mode: String,
}

impl GitFileContents {
    pub(crate) fn text(&self) -> Option<&str> {
        if self.bytes.contains(&0) {
            return None;
        }
        std::str::from_utf8(&self.bytes).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitDiffContents {
    pub before: Option<GitFileContents>,
    pub after: Option<GitFileContents>,
    pub original_path: Option<PathBuf>,
    pub binary: bool,
}

struct WorktreeModes {
    index: Option<String>,
    trust_filemode: bool,
    emulate_symlinks: bool,
}

async fn worktree_modes(root: &Path, index: Option<String>) -> Result<WorktreeModes, GitError> {
    let trust_filemode = execute(root, GitOperation::ReadFileMode).await?.trim() == "true";
    let emulate_symlinks = if cfg!(windows) {
        execute(root, GitOperation::ReadSymlinks).await?.trim() == "false"
    } else {
        false
    };
    Ok(WorktreeModes {
        index,
        trust_filemode,
        emulate_symlinks,
    })
}

pub(crate) async fn read_diff_contents(
    repository: &Path,
    path: &Path,
    comparison: &GitDiffComparison,
) -> Result<GitDiffContents, GitError> {
    validate_path(path)?;
    if path == Path::new(".") {
        return Err(GitError::InvalidReference);
    }
    let service = LocalGitService::open(repository).await?;
    let root = service.root();
    let (before, after, original_path) = match comparison {
        GitDiffComparison::Staged => {
            let status = service.status().await?;
            let original = status
                .staged
                .iter()
                .find(|file| Path::new(&file.path) == path)
                .and_then(|file| file.original_path.as_deref())
                .map(PathBuf::from);
            let before = if status.head == HeadState::Unborn {
                None
            } else {
                let revision = status.head_oid.as_deref().ok_or(GitError::InvalidOutput)?;
                read_tree_file(root, revision, original.as_deref().unwrap_or(path)).await?
            };
            (before, read_index_file(root, path).await?, original)
        }
        GitDiffComparison::WorkingTree => {
            let status = service.status().await?;
            let original = status
                .unstaged
                .iter()
                .find(|file| {
                    Path::new(&file.path) == path && matches!(file.worktree_status, 'R' | 'C')
                })
                .and_then(|file| file.original_path.as_deref())
                .map(PathBuf::from);
            let before = read_index_file(root, original.as_deref().unwrap_or(path)).await?;
            let modes = worktree_modes(root, before.as_ref().map(|file| file.mode.clone())).await?;
            let after = if let Some(index) = before.as_ref().filter(|file| file.mode == "160000") {
                read_worktree_submodule(&root.join(path), index, modes).await?
            } else {
                read_worktree_file(root.join(path), modes).await?
            };
            (before, after, original)
        }
        GitDiffComparison::Untracked => {
            let modes = worktree_modes(root, None).await?;
            (
                None,
                read_worktree_file(root.join(path), modes).await?,
                None,
            )
        }
        GitDiffComparison::Commit(commit) => {
            validate_reference(commit)?;
            let output = execute(
                root,
                GitOperation::CommitParents {
                    commit: commit.clone(),
                },
            )
            .await?;
            let mut commits = output.split_whitespace();
            let after_revision = commits.next().ok_or(GitError::InvalidOutput)?;
            let before_revision = commits.next();
            let original = if let Some(before_revision) = before_revision {
                renamed_from(root, before_revision, after_revision, path).await?
            } else {
                None
            };
            let before = if let Some(before_revision) = before_revision {
                read_tree_file(root, before_revision, original.as_deref().unwrap_or(path)).await?
            } else {
                None
            };
            (
                before,
                read_tree_file(root, after_revision, path).await?,
                original,
            )
        }
        GitDiffComparison::Revisions { before, after } => {
            validate_reference(before)?;
            validate_reference(after)?;
            let before_revision = resolve_commit(root, before).await?;
            let after_revision = resolve_commit(root, after).await?;
            let original = renamed_from(root, &before_revision, &after_revision, path).await?;
            let before =
                read_tree_file(root, &before_revision, original.as_deref().unwrap_or(path)).await?;
            (
                before,
                read_tree_file(root, &after_revision, path).await?,
                original,
            )
        }
    };
    if before.is_none() && after.is_none() {
        return Err(GitError::InvalidReference);
    }
    let attribute = GitOperation::ReadDiffAttribute {
        path: path.to_owned(),
    };
    let attributes = execute_bytes(root, &attribute, &attribute.arguments()).await?;
    let binary = attributes.split(|byte| *byte == 0).nth(2) == Some(b"unset".as_slice())
        || before
            .iter()
            .chain(after.iter())
            .any(|file| file.text().is_none());
    Ok(GitDiffContents {
        before,
        after,
        original_path,
        binary,
    })
}

async fn read_tree_file(
    root: &Path,
    revision: &str,
    path: &Path,
) -> Result<Option<GitFileContents>, GitError> {
    let operation = GitOperation::ReadTreeEntry {
        revision: revision.to_owned(),
        path: path.to_owned(),
    };
    let output = execute_bytes(root, &operation, &operation.arguments()).await?;
    let Some(record) = output
        .split(|byte| *byte == 0)
        .find(|record| !record.is_empty())
    else {
        return Ok(None);
    };
    let separator = record
        .iter()
        .position(|byte| *byte == b'\t')
        .ok_or(GitError::InvalidOutput)?;
    let actual_path =
        std::str::from_utf8(&record[separator + 1..]).map_err(|_| GitError::InvalidOutput)?;
    if Path::new(actual_path) != path {
        return Err(GitError::InvalidReference);
    }
    let mut fields = std::str::from_utf8(&record[..separator])
        .map_err(|_| GitError::InvalidOutput)?
        .split_whitespace();
    let mode = fields.next().ok_or(GitError::InvalidOutput)?;
    let kind = fields.next().ok_or(GitError::InvalidOutput)?;
    let object = fields.next().ok_or(GitError::InvalidOutput)?;
    match kind {
        "blob" => Ok(Some(read_blob(root, mode, object).await?)),
        "commit" => Ok(Some(submodule_contents(object))),
        _ => Err(GitError::InvalidOutput),
    }
}

async fn read_index_file(root: &Path, path: &Path) -> Result<Option<GitFileContents>, GitError> {
    let operation = GitOperation::ReadIndexEntry {
        path: path.to_owned(),
    };
    let output = execute_bytes(root, &operation, &operation.arguments()).await?;
    let Some(record) = output
        .split(|byte| *byte == 0)
        .find(|record| !record.is_empty())
    else {
        return Ok(None);
    };
    let separator = record
        .iter()
        .position(|byte| *byte == b'\t')
        .ok_or(GitError::InvalidOutput)?;
    let actual_path =
        std::str::from_utf8(&record[separator + 1..]).map_err(|_| GitError::InvalidOutput)?;
    if Path::new(actual_path) != path {
        return Err(GitError::InvalidReference);
    }
    let mut fields = std::str::from_utf8(&record[..separator])
        .map_err(|_| GitError::InvalidOutput)?
        .split_whitespace();
    let mode = fields.next().ok_or(GitError::InvalidOutput)?;
    let object = fields.next().ok_or(GitError::InvalidOutput)?;
    if fields.next() != Some("0") {
        return Err(GitError::UnresolvedConflict);
    }
    if mode == "160000" {
        Ok(Some(submodule_contents(object)))
    } else {
        Ok(Some(read_blob(root, mode, object).await?))
    }
}

async fn read_blob(root: &Path, mode: &str, object: &str) -> Result<GitFileContents, GitError> {
    let operation = GitOperation::ReadBlob {
        object: object.to_owned(),
    };
    let bytes = execute_bytes(root, &operation, &operation.arguments()).await?;
    Ok(GitFileContents {
        bytes,
        mode: mode.to_owned(),
    })
}

fn submodule_contents(object: &str) -> GitFileContents {
    GitFileContents {
        bytes: format!("Subproject commit {object}\n").into_bytes(),
        mode: "160000".to_owned(),
    }
}

async fn resolve_commit(root: &Path, reference: &str) -> Result<String, GitError> {
    let output = execute(
        root,
        GitOperation::CommitParents {
            commit: reference.to_owned(),
        },
    )
    .await?;
    output
        .split_whitespace()
        .next()
        .map(str::to_owned)
        .ok_or(GitError::InvalidOutput)
}

async fn read_worktree_submodule(
    path: &Path,
    index: &GitFileContents,
    modes: WorktreeModes,
) -> Result<Option<GitFileContents>, GitError> {
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_dir() {
        return read_worktree_file(path.to_owned(), modes).await;
    }
    if !path.join(".git").exists() {
        return Ok(Some(index.clone()));
    }
    let revision = resolve_commit(path, "HEAD").await?;
    let status = super::status::read(path).await?;
    let revision = if status.changed_path_count() > 0 {
        format!("{revision}-dirty")
    } else {
        revision
    };
    Ok(Some(submodule_contents(&revision)))
}

async fn read_worktree_file(
    path: PathBuf,
    modes: WorktreeModes,
) -> Result<Option<GitFileContents>, GitError> {
    blocking::unblock(move || {
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(GitError::InvalidOutput),
        };
        let (bytes, mode) = if metadata.file_type().is_symlink() {
            let target = std::fs::read_link(path).map_err(|_| GitError::InvalidOutput)?;
            (target.as_os_str().as_encoded_bytes().to_vec(), "120000")
        } else if metadata.is_file() {
            let regular_index_mode = modes
                .index
                .as_deref()
                .filter(|mode| matches!(*mode, "100644" | "100755"))
                .unwrap_or("100644");
            let mode = if modes.emulate_symlinks && modes.index.as_deref() == Some("120000") {
                "120000"
            } else if modes.trust_filemode {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if metadata.permissions().mode() & 0o111 != 0 {
                        "100755"
                    } else {
                        "100644"
                    }
                }
                #[cfg(not(unix))]
                {
                    regular_index_mode
                }
            } else {
                regular_index_mode
            };
            (
                std::fs::read(path).map_err(|_| GitError::InvalidOutput)?,
                mode,
            )
        } else {
            return Err(GitError::InvalidOutput);
        };
        Ok(Some(GitFileContents {
            bytes,
            mode: mode.to_owned(),
        }))
    })
    .await
}

async fn renamed_from(
    root: &Path,
    before: &str,
    after: &str,
    path: &Path,
) -> Result<Option<PathBuf>, GitError> {
    let operation = GitOperation::DiffRenames {
        before: before.to_owned(),
        after: after.to_owned(),
    };
    let output = execute_bytes(root, &operation, &operation.arguments()).await?;
    let mut fields = output
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty());
    while let Some(status) = fields.next() {
        let first_path = fields.next().ok_or(GitError::InvalidOutput)?;
        if status
            .first()
            .is_some_and(|status| matches!(status, b'R' | b'C'))
        {
            let second_path = fields.next().ok_or(GitError::InvalidOutput)?;
            let second_path =
                std::str::from_utf8(second_path).map_err(|_| GitError::InvalidOutput)?;
            if Path::new(second_path) == path {
                let first_path =
                    std::str::from_utf8(first_path).map_err(|_| GitError::InvalidOutput)?;
                return Ok(Some(PathBuf::from(first_path)));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
#[path = "contents_tests.rs"]
mod tests;
