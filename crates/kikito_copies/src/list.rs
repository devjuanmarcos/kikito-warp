use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;
use chrono::{DateTime, Local, TimeZone as _};

use crate::git::Git;
use crate::prepare::ignored_files;
use crate::saved::{self, SavedCopy};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Overview {
    /// The branch the copies are compared with.
    pub base: Option<String>,
    /// The first one is the main copy.
    pub copies: Vec<WorkingCopy>,
    pub saved: Vec<SavedCopy>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkingCopy {
    pub folder: PathBuf,
    /// `None` when the copy is at a commit, outside any branch.
    pub branch: Option<String>,
    pub main: bool,
    /// Why the copy is locked; empty when no reason was given.
    pub locked: Option<String>,
    /// The folder is gone but Git still lists the copy.
    pub missing: bool,
    /// Files the copy needs and only the main copy has.
    pub lacking: Vec<String>,
    pub state: Result<CopyState, String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CopyState {
    pub changed: usize,
    /// Commits that are not in the base yet; `None` without a base to compare with.
    pub ahead: Option<usize>,
    pub last_activity: Option<DateTime<Local>>,
}

pub fn read(project: &Path) -> Result<Overview> {
    let mut copies = listed(project)?;
    let base = base_branch(project)?;
    let needed: Vec<String> = match copies.as_slice() {
        [main, _, ..] if !main.missing => ignored_files(&main.folder)?
            .into_iter()
            .filter(|file| file.needed)
            .map(|file| file.path)
            .collect(),
        _ => Vec::new(),
    };
    for copy in &mut copies {
        if !copy.missing {
            if !copy.main {
                copy.lacking = needed
                    .iter()
                    .filter(|path| fs::symlink_metadata(copy.folder.join(path)).is_err())
                    .cloned()
                    .collect();
            }
            copy.state = state(&copy.folder, base.as_ref()).map_err(|error| format!("{error:#}"));
        }
    }
    Ok(Overview {
        base: base.map(|base| base.name),
        copies,
        saved: saved::list(project)?,
    })
}

/// The copies as Git lists them, without their state.
pub(crate) fn listed(project: &Path) -> Result<Vec<WorkingCopy>> {
    let mut copies = parse(&Git::at(project).text(&["worktree", "list", "--porcelain", "-z"])?);
    for copy in &mut copies {
        copy.missing = !copy.folder.is_dir();
    }
    Ok(copies)
}

pub(crate) fn parse(output: &str) -> Vec<WorkingCopy> {
    let mut copies: Vec<WorkingCopy> = Vec::new();
    for field in output.split('\0') {
        let (key, value) = field.split_once(' ').unwrap_or((field, ""));
        if key == "worktree" {
            copies.push(WorkingCopy {
                folder: PathBuf::from(value),
                branch: None,
                main: copies.is_empty(),
                locked: None,
                missing: false,
                lacking: Vec::new(),
                state: Ok(CopyState::default()),
            });
            continue;
        }
        let Some(copy) = copies.last_mut() else {
            continue;
        };
        match key {
            "branch" => {
                copy.branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_owned(),
                )
            }
            "locked" => copy.locked = Some(value.to_owned()),
            _ => {}
        }
    }
    copies
}

pub(crate) struct Base {
    name: String,
    pub(crate) references: Vec<String>,
}

pub(crate) fn base_branch(project: &Path) -> Result<Option<Base>> {
    let git = Git::at(project);
    let default = git
        .line(&["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])
        .ok()
        .and_then(|name| name.strip_prefix("origin/").map(str::to_owned));
    let names = default
        .into_iter()
        .chain(["main".to_owned(), "master".to_owned()]);
    for name in names {
        let mut references = Vec::new();
        for reference in [
            format!("refs/heads/{name}"),
            format!("refs/remotes/origin/{name}"),
        ] {
            if git.succeeds(&["show-ref", "--verify", "--quiet", &reference])? {
                references.push(reference);
            }
        }
        if !references.is_empty() {
            return Ok(Some(Base { name, references }));
        }
    }
    Ok(None)
}

fn state(folder: &Path, base: Option<&Base>) -> Result<CopyState> {
    let git = Git::at(folder);
    let changed =
        changed_paths(&git.text(&["status", "--porcelain=v1", "-z", "--untracked-files=all"])?);
    let ahead = match base {
        Some(base) => {
            let mut arguments = vec!["rev-list", "--count", "HEAD", "--not"];
            arguments.extend(base.references.iter().map(String::as_str));
            Some(git.line(&arguments)?.parse()?)
        }
        None => None,
    };
    let committed = git
        .line(&["log", "-1", "--format=%ct"])?
        .parse()
        .ok()
        .and_then(|seconds| Local.timestamp_opt(seconds, 0).single());
    let edited = changed
        .iter()
        .filter_map(|path| {
            fs::symlink_metadata(folder.join(path))
                .ok()?
                .modified()
                .ok()
        })
        .max()
        .map(|time: SystemTime| DateTime::<Local>::from(time));
    Ok(CopyState {
        changed: changed.len(),
        ahead,
        last_activity: committed.max(edited),
    })
}

/// The paths of `git status --porcelain=v1 -z`, where a rename also carries its old path.
pub(crate) fn changed_paths(status: &str) -> Vec<String> {
    let mut paths = Vec::new();
    let mut fields = status.split('\0');
    while let Some(field) = fields.next() {
        let (Some(code), Some(path)) = (field.get(..2), field.get(3..)) else {
            continue;
        };
        if code.contains(['R', 'C']) {
            fields.next();
        }
        paths.push(path.to_owned());
    }
    paths
}
