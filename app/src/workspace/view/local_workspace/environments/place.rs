//! Where environments are saved: a project, or a worktree or another folder inside it.

use std::path::{Path, PathBuf};
use std::{fmt, fs};

use kikito_environments::project_with_environments;

use crate::local_workspace::model::{ProjectId, normalize_path_key};

/// Two places may have environments of the same name: each one runs the code of its own folder.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Place {
    pub project: ProjectId,
    /// Position in [`InnerFolders`], or `None` for the project's own folder.
    inner: Option<usize>,
}

impl Place {
    pub(super) fn is_inner(self) -> bool {
        self.inner.is_some()
    }
}

impl From<ProjectId> for Place {
    fn from(project: ProjectId) -> Self {
        Self {
            project,
            inner: None,
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner {
            Some(inner) => write!(formatter, "{}/{inner}", self.project),
            None => write!(formatter, "{}", self.project),
        }
    }
}

/// Folders inside projects where agents keep environments. None leaves the list, so that a
/// [`Place`] always means the same folder.
#[derive(Default)]
pub(super) struct InnerFolders(Vec<(ProjectId, PathBuf)>);

impl InnerFolders {
    /// The place whose environments are the closest ones around `folder`, which is inside the
    /// project at `root` or in a worktree of it.
    pub(super) fn place_of(&mut self, project: ProjectId, root: &Path, folder: &Path) -> Place {
        let belongs = |saved: &PathBuf| {
            !is_same(saved, root)
                && (is_inside(saved, root)
                    || linked_worktree(folder).is_some_and(|worktree| {
                        is_same(saved, &worktree.folder) || is_inside(saved, &worktree.folder)
                    }))
        };
        let Some(saved_in) = project_with_environments(folder).filter(belongs) else {
            return project.into();
        };
        let known = self
            .0
            .iter()
            .position(|(owner, known)| *owner == project && is_same(known, &saved_in));
        let inner = known.unwrap_or_else(|| {
            self.0.push((project, saved_in));
            self.0.len() - 1
        });
        Place {
            project,
            inner: Some(inner),
        }
    }

    /// The folder of `place`, or `None` for the project's own.
    pub(super) fn folder(&self, place: Place) -> Option<&Path> {
        let (_, folder) = self.0.get(place.inner?)?;
        Some(folder)
    }

    pub(super) fn places_in(&self, project: ProjectId) -> impl Iterator<Item = Place> {
        self.0
            .iter()
            .enumerate()
            .filter(move |(_, (owner, _))| *owner == project)
            .map(move |(inner, _)| Place {
                project,
                inner: Some(inner),
            })
    }
}

/// A worktree that `git worktree add` made.
#[derive(Debug, PartialEq)]
pub(super) struct LinkedWorktree {
    folder: PathBuf,
    /// Folder of the repository it was made from.
    pub main: PathBuf,
}

/// The worktree around `folder`, unless it is the repository's own.
pub(super) fn linked_worktree(folder: &Path) -> Option<LinkedWorktree> {
    let worktree = folder
        .ancestors()
        .find(|folder| folder.join(".git").exists())?;
    let pointer = fs::read_to_string(worktree.join(".git")).ok()?;
    let git_dir = worktree.join(pointer.trim().strip_prefix("gitdir:")?.trim());
    // <main>/.git/worktrees/<name>, unlike the folder of a submodule.
    let worktrees = git_dir.parent().filter(|dir| dir.ends_with("worktrees"))?;
    let git = worktrees.parent().filter(|dir| dir.ends_with(".git"))?;
    Some(LinkedWorktree {
        folder: worktree.to_path_buf(),
        main: git.parent()?.to_path_buf(),
    })
}

fn key(folder: &Path) -> Option<String> {
    normalize_path_key(&folder.to_string_lossy()).ok()
}

fn is_same(one: &Path, other: &Path) -> bool {
    key(one).is_some_and(|one| Some(one) == key(other))
}

fn is_inside(folder: &Path, root: &Path) -> bool {
    let (Some(folder), Some(root)) = (key(folder), key(root)) else {
        return false;
    };
    folder
        .strip_prefix(root.as_str())
        .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
