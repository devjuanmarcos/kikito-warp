use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use chrono::{DateTime, Local, TimeZone as _};
use serde::{Deserialize, Serialize};

use crate::git::Git;
use crate::list;

/// Outside `refs/heads` and `refs/tags`, so nothing here is pushed or shows up as a branch.
const REFERENCES: &str = "refs/kikito/copias/";
const TITLE: &str = "Cópia limpa pelo Kikito Terminal";

/// What a cleaned copy had and no branch keeps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedCopy {
    pub id: String,
    pub commit: String,
    pub folder: PathBuf,
    pub branch: Option<String>,
    /// Files that were not committed.
    pub files: usize,
    pub time: DateTime<Local>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Restored {
    pub folder: PathBuf,
    /// The branch moved on or is open elsewhere, so the copy came back outside it.
    pub detached: bool,
}

#[derive(Deserialize, Serialize)]
struct Description {
    folder: String,
    branch: Option<String>,
}

/// Everything in a copy as Git trees: what was staged and what was in the folder.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) head: String,
    pub(crate) staged: String,
    pub(crate) files: String,
}

impl Snapshot {
    /// Reads `folder` through an index of its own, which also sees files that the index of the
    /// copy was told to ignore. Reading again with the same `index` only looks at what changed.
    pub(crate) fn take(folder: &Path, index: &Path) -> Result<Self> {
        let git = Git::at(folder);
        let head = git.line(&["rev-parse", "--verify", "HEAD^{commit}"])?;
        let staged = git.line(&["write-tree"])?;
        let own = Git::with_index(folder, index);
        if !index.exists() {
            own.text(&["read-tree", "HEAD"])?;
        }
        own.text(&["-c", "core.safecrlf=false", "add", "--all"])?;
        if own
            .text(&["ls-files", "--stage", "-z"])?
            .split('\0')
            .any(|entry| entry.starts_with("160000 "))
        {
            bail!("Esta cópia tem um submódulo ou outro repositório dentro dela.");
        }
        Ok(Self {
            head,
            staged,
            files: own.line(&["write-tree"])?,
        })
    }
}

/// Keeps `snapshot` and returns its id, or `None` when branches and tags already hold it all.
pub(crate) fn save(
    project: &Path,
    folder: &Path,
    branch: Option<&str>,
    snapshot: &Snapshot,
) -> Result<Option<String>> {
    let git = Git::at(project);
    let Snapshot {
        head,
        staged,
        files,
    } = snapshot;
    let tree = git.line(&["rev-parse", "--verify", &format!("{head}^{{tree}}")])?;
    if *staged == tree && *files == tree && (branch.is_some() || is_kept(&git, head)?) {
        return Ok(None);
    }
    let description = serde_json::to_string(&Description {
        folder: folder
            .to_str()
            .context("A pasta da cópia tem um nome fora do UTF-8.")?
            .to_owned(),
        branch: branch.map(str::to_owned),
    })?;
    // The shape of a stash, so `git stash apply --index` also works by hand.
    let index = git.line(&["commit-tree", staged, "-p", head, "-m", TITLE])?;
    let commit = git.line(&[
        "commit-tree",
        files,
        "-p",
        head,
        "-p",
        &index,
        "-m",
        TITLE,
        "-m",
        &description,
    ])?;
    // Two equal copies saved in the same second would be the same commit, hence the time.
    let id = format!(
        "{}-{}",
        Local::now().format("%Y%m%d%H%M%S%3f"),
        &commit[..8]
    );
    git.text(&["update-ref", &format!("{REFERENCES}{id}"), &commit, ""])?;
    Ok(Some(id))
}

fn is_kept(git: &Git, commit: &str) -> Result<bool> {
    let holders = git.line(&[
        "for-each-ref",
        "--count=1",
        "--contains",
        commit,
        "--format=%(refname)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ])?;
    Ok(!holders.is_empty())
}

/// The saved copies, newest first.
pub(crate) fn list(project: &Path) -> Result<Vec<SavedCopy>> {
    let output = Git::at(project).text(&[
        "for-each-ref",
        "--sort=-refname",
        "--format=%(refname)%00%(objectname)%00%(committerdate:unix)%00%(contents:body)%00",
        REFERENCES,
    ])?;
    let git = Git::at(project);
    let fields: Vec<&str> = output.split('\0').collect();
    Ok(fields
        .chunks_exact(4)
        .filter_map(|entry| {
            let description: Description = serde_json::from_str(entry[3].trim()).ok()?;
            Some(SavedCopy {
                id: entry[0].trim().strip_prefix(REFERENCES)?.to_owned(),
                commit: entry[1].to_owned(),
                folder: PathBuf::from(description.folder),
                branch: description.branch,
                files: git
                    .text(&[
                        "diff",
                        "--name-only",
                        "-z",
                        &format!("{0}^1", entry[1]),
                        entry[1],
                    ])
                    .ok()?
                    .split_terminator('\0')
                    .count(),
                time: Local.timestamp_opt(entry[2].parse().ok()?, 0).single()?,
            })
        })
        .collect())
}

fn find(project: &Path, id: &str) -> Result<SavedCopy> {
    list(project)?
        .into_iter()
        .find(|saved| saved.id == id)
        .context("Esta cópia guardada não existe mais.")
}

/// Creates the copy again in the folder where it was, with what was staged and what was not.
pub fn restore(project: &Path, id: &str) -> Result<Restored> {
    let saved = find(project, id)?;
    let folder = saved
        .folder
        .to_str()
        .context("A pasta da cópia tem um nome fora do UTF-8.")?;
    if saved.folder.exists() {
        bail!("Já existe algo em {folder}. Mude essa pasta de lugar para recuperar a cópia.");
    }
    let git = Git::at(project);
    let commit = saved.commit.as_str();
    let head = git.line(&["rev-parse", "--verify", &format!("{commit}^1")])?;
    let detached = match &saved.branch {
        None => {
            git.text(&["worktree", "add", "--detach", folder, &head])?;
            false
        }
        Some(branch) => {
            let reference = format!("refs/heads/{branch}");
            let exists = git.succeeds(&["show-ref", "--verify", "--quiet", &reference])?;
            let is_open = list::listed(project)?
                .iter()
                .any(|copy| copy.branch.as_ref() == Some(branch));
            if !exists {
                git.text(&["worktree", "add", "-b", branch, folder, &head])?;
                false
            } else if !is_open && git.line(&["rev-parse", "--verify", &reference])? == head {
                git.text(&["worktree", "add", folder, branch])?;
                false
            } else {
                git.text(&["worktree", "add", "--detach", folder, &head])?;
                true
            }
        }
    };
    let copy = Git::at(&saved.folder);
    copy.text(&["read-tree", "--reset", "-u", commit])
        .and_then(|_| copy.text(&["read-tree", &format!("{commit}^2")]))
        .context("A cópia voltou, mas sem as alterações. Elas continuam guardadas na lista.")?;
    // The work is in the folder now, except for a commit that only this reference holds.
    if saved.branch.is_some() && !detached || is_kept(&git, &head)? {
        discard(project, id)?;
    }
    Ok(Restored {
        folder: saved.folder,
        detached,
    })
}

/// Throws away what was kept of a cleaned copy. There is no way back.
pub fn discard(project: &Path, id: &str) -> Result<()> {
    let saved = find(project, id)?;
    Git::at(project).text(&[
        "update-ref",
        "-d",
        &format!("{REFERENCES}{id}"),
        &saved.commit,
    ])?;
    Ok(())
}
