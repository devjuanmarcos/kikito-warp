//! Tells the files a person saved from the ones tools write, to know when to repeat a task.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;

use command::blocking::Command;
use sha2::{Digest, Sha256};

/// Written by tools even in projects without a `.gitignore`.
const TOOL_FOLDERS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "venv",
    "coverage",
    "__pycache__",
];
/// A larger change is a checkout or an install, which always counts.
const MAX_CHECKED_FILES: usize = 200;
const MAX_HASHED_BYTES: u64 = 4 * 1024 * 1024;

/// Whether changes in `path` may come from someone editing `project`.
pub fn is_watched(project: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(project) else {
        return false;
    };
    let names: Vec<_> = relative
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy()),
            Component::Prefix(_)
            | Component::RootDir
            | Component::CurDir
            | Component::ParentDir => None,
        })
        .collect();
    let Some((last, folders)) = names.split_last() else {
        return true;
    };
    let is_temporary =
        last.ends_with('~') || last.ends_with(".swp") || last.ends_with(".tmp") || last == "4913";
    !is_temporary
        && !folders.iter().any(|name| name.starts_with('.'))
        && !names
            .iter()
            .any(|name| TOOL_FOLDERS.contains(&name.as_ref()))
}

/// What the files had when they last changed.
#[derive(Debug, Default)]
pub struct SavedFiles {
    contents: HashMap<PathBuf, [u8; 32]>,
}

impl SavedFiles {
    /// The files among `paths` that changed since the last time and are not ignored by Git. A
    /// formatter that writes the same content again changes nothing.
    pub fn changed(
        &mut self,
        project: &Path,
        paths: impl IntoIterator<Item = PathBuf>,
    ) -> Vec<PathBuf> {
        let mut changed: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| is_watched(project, path) && self.has_changed(path))
            .collect();
        if !changed.is_empty() && changed.len() <= MAX_CHECKED_FILES {
            let ignored = ignored_by_git(project, &changed);
            changed.retain(|path| !ignored.contains(path));
        }
        changed
    }

    fn has_changed(&mut self, path: &Path) -> bool {
        let Ok(metadata) = fs::metadata(path) else {
            self.contents.remove(path);
            return true;
        };
        if metadata.is_dir() {
            return false;
        }
        if metadata.len() > MAX_HASHED_BYTES {
            return true;
        }
        let Ok(contents) = fs::read(path) else {
            return true;
        };
        let hash: [u8; 32] = Sha256::digest(contents).into();
        self.contents.insert(path.to_path_buf(), hash) != Some(hash)
    }
}

/// Nothing is ignored outside a repository or without Git.
fn ignored_by_git(project: &Path, paths: &[PathBuf]) -> HashSet<PathBuf> {
    let list = || {
        let mut git = Command::new("git")
            .args(["check-ignore", "-z", "--stdin"])
            .current_dir(project)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let input: String = paths
            .iter()
            .filter_map(|path| path.to_str())
            .flat_map(|path| [path, "\0"])
            .collect();
        // Dropped before waiting: Git goes on until its input ends.
        let written = git.stdin.take()?.write_all(input.as_bytes());
        let output = git.wait_with_output().ok()?;
        written.ok()?;
        String::from_utf8(output.stdout).ok()
    };
    list()
        .unwrap_or_default()
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
#[path = "saves_tests.rs"]
mod tests;
