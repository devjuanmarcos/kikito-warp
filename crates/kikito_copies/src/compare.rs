use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Local, TimeZone as _};

use crate::clean::{main_copy, registered};
use crate::git::Git;
use crate::list::{changed_paths, listed};

/// What a copy has that the main copy does not, committed or not.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Comparison {
    pub folder: PathBuf,
    pub branch: Option<String>,
    /// The branch open in the main copy, or `None` when it is outside any branch.
    pub target: Option<String>,
    pub target_commit: String,
    /// The commit where both sides parted.
    pub base: String,
    pub head: String,
    /// The files of the copy as a commit that no branch holds; `head` when all is committed.
    pub snapshot: String,
    pub files: Vec<FileChange>,
    /// Newest first.
    pub commits: Vec<NewCommit>,
    pub uncommitted: usize,
    /// Files that both sides changed; `None` when this Git cannot tell beforehand.
    pub conflicts: Option<Vec<String>>,
    /// Files still in conflict while the copy receives the main one; `None` outside a merge.
    pub unresolved: Option<Vec<String>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileChange {
    pub path: String,
    /// The letter of `git diff --name-status`.
    pub status: char,
    /// Lines added and removed, or `None` for a binary file.
    pub lines: Option<(usize, usize)>,
    pub uncommitted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewCommit {
    pub subject: String,
    pub time: DateTime<Local>,
}

pub fn compare(project: &Path, folder: &Path) -> Result<Comparison> {
    let main = main_copy(project)?;
    let copy = registered(project, folder)?;
    if copy.missing {
        bail!("A pasta desta cópia não existe mais.");
    }
    let git = Git::at(&copy.folder);
    let target_commit = head(&Git::at(&main))?;
    let head = head(&git)?;
    let base = git
        .line(&["merge-base", &target_commit, &head])
        .context("Esta cópia não tem nenhum commit em comum com a pasta principal.")?;
    let changed = uncommitted(&git)?;
    let snapshot = if changed.is_empty() {
        head.clone()
    } else {
        snapshot(&git, &copy.folder, &head)?
    };
    Ok(Comparison {
        target: listed(project)?
            .into_iter()
            .next()
            .and_then(|main| main.branch),
        files: files(&git, &base, &snapshot, &changed)?,
        commits: commits(&git, &target_commit, &head)?,
        uncommitted: changed.len(),
        conflicts: preview(&git, &target_commit, &snapshot)?.map(|(_, conflicts)| conflicts),
        unresolved: unresolved(&git)?,
        folder: copy.folder,
        branch: copy.branch,
        target_commit,
        base,
        head,
        snapshot,
    })
}

pub(crate) fn head(git: &Git) -> Result<String> {
    git.line(&["rev-parse", "--verify", "HEAD^{commit}"])
}

pub(crate) fn uncommitted(git: &Git) -> Result<Vec<String>> {
    Ok(changed_paths(&git.text(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
    ])?))
}

/// Reads the folder through an index of its own, so what the user staged stays as it is.
fn snapshot(git: &Git, folder: &Path, head: &str) -> Result<String> {
    let private = PathBuf::from(git.line(&["rev-parse", "--absolute-git-dir"])?);
    let index = private.join("kikito-compare-index");
    // The times in the real index spare Git from reading every file again.
    fs::copy(private.join("index"), &index).context("Não foi possível ler esta cópia.")?;
    let own = Git::with_index(folder, &index);
    let tree = own
        .text(&["-c", "core.safecrlf=false", "add", "--all"])
        .and_then(|_| own.line(&["write-tree"]));
    let _ = fs::remove_file(&index);
    // Equal files give the same commit, so a comparison that is already open is found again.
    Git::at(folder).at_epoch().line(&[
        "commit-tree",
        &tree?,
        "-p",
        head,
        "-m",
        "Comparação do Kikito",
    ])
}

fn files(git: &Git, before: &str, after: &str, uncommitted: &[String]) -> Result<Vec<FileChange>> {
    let uncommitted: HashSet<&str> = uncommitted.iter().map(String::as_str).collect();
    let lines = line_counts(&git.text(&["diff", "--numstat", "-M", "-z", before, after])?);
    let names = git.text(&["diff", "--name-status", "-M", "-z", before, after])?;
    Ok(statuses(&names)
        .into_iter()
        .map(|(status, path)| FileChange {
            lines: lines.get(&path).copied().flatten(),
            uncommitted: uncommitted.contains(path.as_str()),
            status,
            path,
        })
        .collect())
}

/// `git diff --name-status -z`, where a rename has the old path and then the new one.
pub(crate) fn statuses(output: &str) -> Vec<(char, String)> {
    let mut files = Vec::new();
    let mut fields = output.split_terminator('\0');
    while let Some(status) = fields.next().and_then(|field| field.chars().next()) {
        let old = fields.next();
        let path = if matches!(status, 'R' | 'C') {
            fields.next()
        } else {
            old
        };
        if let Some(path) = path {
            files.push((status, path.to_owned()));
        }
    }
    files
}

/// `git diff --numstat -z`, where a rename leaves the path empty and gives both afterwards.
pub(crate) fn line_counts(output: &str) -> HashMap<String, Option<(usize, usize)>> {
    let mut counts = HashMap::new();
    let mut fields = output.split_terminator('\0');
    while let Some(field) = fields.next() {
        let mut parts = field.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            fields.next();
            fields.next().unwrap_or_default()
        } else {
            path
        };
        let lines = added.parse().ok().zip(removed.parse().ok());
        counts.insert(path.to_owned(), lines);
    }
    counts
}

fn commits(git: &Git, target: &str, head: &str) -> Result<Vec<NewCommit>> {
    let output = git.text(&["log", "-z", "--format=%s%x00%ct", head, "--not", target])?;
    let fields: Vec<&str> = output.split('\0').collect();
    Ok(fields
        .chunks_exact(2)
        .filter_map(|commit| {
            Some(NewCommit {
                subject: commit[0].to_owned(),
                time: Local
                    .timestamp_opt(commit[1].trim().parse().ok()?, 0)
                    .single()?,
            })
        })
        .collect())
}

/// The merged files and the conflicts, without touching any folder. `None` before Git 2.38.
pub(crate) fn preview(
    git: &Git,
    ours: &str,
    theirs: &str,
) -> Result<Option<(String, Vec<String>)>> {
    let Some(output) = git.text_unless_failed(&[
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
        ours,
        theirs,
    ])?
    else {
        return Ok(None);
    };
    let mut fields = output
        .split('\0')
        .map(|field| field.trim_matches('\n'))
        .filter(|field| !field.is_empty());
    Ok(fields
        .next()
        .map(|tree| (tree.to_owned(), fields.map(str::to_owned).collect())))
}

/// The files in conflict, or `None` when no merge is going on.
pub(crate) fn unresolved(git: &Git) -> Result<Option<Vec<String>>> {
    if !git.succeeds(&["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])? {
        return Ok(None);
    }
    let output = git.text(&["diff", "--name-only", "--diff-filter=U", "-z"])?;
    Ok(Some(
        output.split_terminator('\0').map(str::to_owned).collect(),
    ))
}
