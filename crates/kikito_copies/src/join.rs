use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context as _, Result, bail};

use crate::clean::{is_halfway, main_copy, registered};
use crate::compare::{Comparison, head, preview, uncommitted, unresolved};
use crate::git::Git;
use crate::list::listed;

const MOVED: &str = "Algo mudou desde a comparação. Atualize e confira de novo.";

/// A merge into the main copy that can still be undone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Joined {
    pub target: String,
    before: String,
    after: String,
}

/// Merges the commits of a copy into the branch open in the main copy. When Git refuses, the main
/// copy stays as it was.
pub fn join(project: &Path, comparison: &Comparison) -> Result<Joined> {
    let main = main_copy(project)?;
    let target = same_target(project, &main, comparison)?;
    let copy = Git::at(&comparison.folder);
    committed(&copy, comparison)?;
    let git = Git::as_user(&main);
    if is_halfway(&git)? {
        bail!("Há um merge, rebase ou parecido pela metade na pasta principal.");
    }
    if let Some((tree, conflicts)) = preview(&git, &comparison.target_commit, &comparison.head)? {
        if !conflicts.is_empty() {
            bail!("Os dois lados mudaram os mesmos trechos. Traga {target} para a cópia antes.");
        }
        let in_the_way = in_the_way(&git, &main, comparison, &tree)?;
        if !in_the_way.is_empty() {
            bail!(
                "A pasta principal tem alterações ou arquivos sem commit em {}. Faça commit ou \
                 guarde isso antes.",
                names(&in_the_way)
            );
        }
    }
    let merged = git.text(&[
        "merge",
        "--no-edit",
        "-m",
        &format!("Merge {}", described(comparison)),
        &comparison.head,
    ]);
    if let Err(error) = merged {
        if unresolved(&git)?.is_some() {
            git.text(&["merge", "--abort"])
                .context("A junção parou no meio da pasta principal.")?;
        }
        return Err(error);
    }
    Ok(Joined {
        target,
        before: comparison.target_commit.clone(),
        after: head(&git)?,
    })
}

/// Takes the main copy back to where it was before `joined`, if nothing came after it.
pub fn undo_join(project: &Path, joined: &Joined) -> Result<()> {
    let main = main_copy(project)?;
    let git = Git::at(&main);
    let branch = listed(project)?
        .into_iter()
        .next()
        .and_then(|main| main.branch);
    if head(&git)? != joined.after || branch.as_ref() != Some(&joined.target) {
        bail!("A pasta principal já mudou depois da junção, então ela não foi desfeita.");
    }
    // `--keep` gives up instead of losing what is not committed.
    git.text(&["reset", "--keep", &joined.before])?;
    Ok(())
}

/// Merges the main copy into the copy and returns the files left in conflict there.
pub fn bring_target(project: &Path, comparison: &Comparison) -> Result<Vec<String>> {
    let main = main_copy(project)?;
    let target = same_target(project, &main, comparison)?;
    registered(project, &comparison.folder)?;
    let git = Git::as_user(&comparison.folder);
    if is_halfway(&git)? {
        bail!("Há um merge, rebase ou parecido pela metade nesta cópia. Termine ou aborte antes.");
    }
    committed(&git, comparison)?;
    let merged = git.text(&[
        "merge",
        "--no-edit",
        "-m",
        &format!("Merge branch '{target}'"),
        &comparison.target_commit,
    ]);
    match (merged, unresolved(&git)?) {
        (Ok(_), _) => Ok(Vec::new()),
        (Err(_), Some(files)) => Ok(files),
        (Err(error), None) => Err(error),
    }
}

/// Gives up on receiving the main copy; the copy goes back to its last commit.
pub fn abort_target(project: &Path, folder: &Path) -> Result<()> {
    registered(project, folder)?;
    Git::at(folder).text(&["merge", "--abort"])?;
    Ok(())
}

/// Commits everything in a copy. While it receives the main one, `message` is not used.
pub fn commit_all(project: &Path, folder: &Path, message: &str) -> Result<()> {
    registered(project, folder)?;
    let git = Git::as_user(folder);
    let changed = uncommitted(&git)?;
    if let Some(nested) = changed.iter().find(|path| path.ends_with('/')) {
        bail!("Há outro repositório dentro desta cópia: {nested}. Mude-o de lugar antes.");
    }
    let Some(conflicts) = unresolved(&git)? else {
        if is_halfway(&git)? {
            bail!("Há um rebase ou parecido pela metade nesta cópia. Termine ou aborte antes.");
        }
        git.text(&["add", "--all"])?;
        git.text(&["commit", "-m", message])?;
        return Ok(());
    };
    let marked: Vec<String> = conflicts
        .into_iter()
        .filter(|path| has_conflict_marks(&folder.join(path)))
        .collect();
    if !marked.is_empty() {
        bail!("Ainda há marcas de conflito em {}.", names(&marked));
    }
    git.text(&["add", "--all"])?;
    git.text(&["commit", "--no-edit"])?;
    Ok(())
}

fn has_conflict_marks(file: &Path) -> bool {
    fs::read(file).is_ok_and(|bytes| {
        bytes
            .split(|byte| *byte == b'\n')
            .any(|line| line.starts_with(b"<<<<<<< ") || line.starts_with(b">>>>>>> "))
    })
}

fn same_target(project: &Path, main: &Path, comparison: &Comparison) -> Result<String> {
    let branch = listed(project)?
        .into_iter()
        .next()
        .and_then(|main| main.branch);
    if branch != comparison.target || head(&Git::at(main))? != comparison.target_commit {
        bail!(MOVED);
    }
    branch.context("A pasta principal está fora de uma branch. Abra uma branch nela antes.")
}

fn committed(copy: &Git, comparison: &Comparison) -> Result<()> {
    if head(copy)? != comparison.head {
        bail!(MOVED);
    }
    if !uncommitted(copy)?.is_empty() {
        bail!("Esta cópia tem alterações sem commit. Faça commit delas antes.");
    }
    Ok(())
}

/// Files of the main copy that the merge would have to write over.
fn in_the_way(
    git: &Git,
    main: &Path,
    comparison: &Comparison,
    merged: &str,
) -> Result<BTreeSet<String>> {
    let list = |arguments: &[&str]| -> Result<BTreeSet<String>> {
        Ok(git
            .text(arguments)?
            .split_terminator('\0')
            .map(str::to_owned)
            .collect())
    };
    let target = comparison.target_commit.as_str();
    let diff = ["diff", "--name-only", "--no-renames", "-z"];
    let touched = list(&[&diff[..], &[target, merged]].concat())?;
    let added = list(&[&diff[..], &["--diff-filter=A", target, merged]].concat())?;
    let mut found: BTreeSet<String> = uncommitted(git)?
        .into_iter()
        .filter(|path| touched.contains(path))
        .collect();
    // Git writes over ignored files without a word.
    found.extend(
        added
            .into_iter()
            .filter(|path| fs::symlink_metadata(main.join(path)).is_ok()),
    );
    if comparison.base != comparison.target_commit {
        // A merge that is not a fast-forward needs nothing staged.
        found.extend(list(&[&diff[..], &["--cached"]].concat())?);
    }
    Ok(found)
}

fn described(comparison: &Comparison) -> String {
    match &comparison.branch {
        Some(branch) => format!("branch '{branch}'"),
        None => format!("commit '{}'", &comparison.head[..7]),
    }
}

fn names<'a>(files: impl IntoIterator<Item = &'a String>) -> String {
    let files: Vec<&str> = files.into_iter().map(String::as_str).collect();
    match files.as_slice() {
        [] | [_] | [_, _] | [_, _, _] => files.join(", "),
        [first, second, third, rest @ ..] => {
            format!("{first}, {second}, {third} e mais {}", rest.len())
        }
    }
}
