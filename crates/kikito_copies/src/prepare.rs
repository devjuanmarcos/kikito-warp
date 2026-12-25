use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::folders::is_rebuilt;
use crate::git::Git;
use crate::list::{base_branch, listed};

/// Tells, in the syntax of `.gitignore`, which ignored files a new copy needs.
const INCLUDE: &str = ".worktreeinclude";
/// Paths sent to Git at a time, below the limit of a command line on Windows.
const PATHS_PER_CALL: usize = 100;

/// What a new copy of the project can start with.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    pub main: PathBuf,
    pub starts: Vec<Start>,
    pub files: Vec<IgnoredFile>,
}

/// Where the branch of a new copy starts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Start {
    pub name: String,
    reference: String,
}

/// A file of the main copy that Git ignores, so a copy is created without it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IgnoredFile {
    /// Relative to the copy, with `/`.
    pub path: String,
    /// The project asks for it, or it is a `.env`.
    pub needed: bool,
}

pub fn plan(project: &Path) -> Result<Plan> {
    let main = listed(project)?
        .into_iter()
        .next()
        .context("O Git não listou nenhuma cópia deste projeto.")?;
    Ok(Plan {
        starts: starts(project, main.branch.as_deref())?,
        files: ignored_files(&main.folder)?,
        main: main.folder,
    })
}

fn starts(project: &Path, current: Option<&str>) -> Result<Vec<Start>> {
    let mut starts: Vec<Start> = base_branch(project)?
        .into_iter()
        .flat_map(|base| base.references)
        .map(Start::at)
        .collect();
    if let Some(current) = current {
        let start = Start::at(format!("refs/heads/{current}"));
        if !starts.contains(&start) {
            starts.push(start);
        }
    }
    Ok(starts)
}

impl Start {
    fn at(reference: String) -> Self {
        let name = reference
            .strip_prefix("refs/heads/")
            .or_else(|| reference.strip_prefix("refs/remotes/"))
            .unwrap_or(&reference)
            .to_owned();
        Self { name, reference }
    }
}

/// The ignored files worth offering, the needed ones first.
pub(crate) fn ignored_files(main: &Path) -> Result<Vec<IgnoredFile>> {
    let git = Git::at(main);
    let status = git.text(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
    ])?;
    let ignored: Vec<&str> = status
        .split('\0')
        .filter_map(|field| field.strip_prefix("!! "))
        .filter(|path| !is_rebuilt(path))
        .collect();
    let mut needed: Vec<String> = if main.join(INCLUDE).is_file() {
        let mut matched = Vec::new();
        for paths in ignored.chunks(PATHS_PER_CALL) {
            let mut arguments = vec![
                "--literal-pathspecs",
                "ls-files",
                "-z",
                "--others",
                "--ignored",
                "--exclude-from=.worktreeinclude",
                "--",
            ];
            arguments.extend(paths);
            matched.extend(
                git.text(&arguments)?
                    .split('\0')
                    .filter(|path| !path.is_empty() && !path.ends_with('/') && !is_rebuilt(path))
                    .map(str::to_owned),
            );
        }
        matched
    } else {
        ignored
            .iter()
            .filter(|path| is_environment_file(path))
            .map(|path| (*path).to_owned())
            .collect()
    };
    needed.sort();
    needed.dedup();
    // A whole folder is only brought when the project asks for it.
    let others: Vec<String> = ignored
        .into_iter()
        .filter(|path| !path.ends_with('/') && !needed.iter().any(|needed| needed == path))
        .map(str::to_owned)
        .collect();
    let file = |needed| move |path| IgnoredFile { path, needed };
    Ok(needed
        .into_iter()
        .map(file(true))
        .chain(others.into_iter().map(file(false)))
        .collect())
}

pub(crate) fn is_environment_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == ".env" || name.starts_with(".env.")
}

/// Creates a copy in `folder`, on a new `branch`.
pub fn create(project: &Path, branch: &str, start: &Start, folder: &Path) -> Result<()> {
    let git = Git::at(project);
    if !git
        .line(&["check-ref-format", "--branch", branch])
        .is_ok_and(|name| name == branch)
    {
        bail!(
            "\"{branch}\" não serve como nome de branch. Use letras, números, - e /, sem espaço."
        );
    }
    if git.succeeds(&[
        "show-ref",
        "--verify",
        "--quiet",
        &format!("refs/heads/{branch}"),
    ])? {
        bail!("A branch {branch} já existe. Escolha outro nome.");
    }
    if fs::symlink_metadata(folder).is_ok() {
        bail!("Já existe algo em {}.", folder.display());
    }
    let path = folder
        .to_str()
        .context("A pasta da cópia tem um nome fora do UTF-8.")?;
    // Without `--no-track`, a push of a branch started at origin/main would go to main.
    git.text(&[
        "worktree",
        "add",
        "--no-track",
        "-b",
        branch,
        path,
        &start.reference,
    ])?;
    Ok(())
}

/// Brings `files` from the main copy and returns the ones that could not be copied. A file that
/// `folder` already has stays as it is.
pub fn bring(main: &Path, folder: &Path, files: &[String]) -> Result<Vec<String>> {
    let root = folder
        .canonicalize()
        .context("A pasta desta cópia não existe mais.")?;
    Ok(files
        .iter()
        .filter(|path| bring_one(&main.join(path), &folder.join(path), &root).is_err())
        .cloned()
        .collect())
}

fn bring_one(source: &Path, target: &Path, root: &Path) -> Result<()> {
    if fs::symlink_metadata(target).is_ok() {
        return Ok(());
    }
    if !fs::symlink_metadata(source)?.is_file() {
        bail!("não é um arquivo");
    }
    let parent = target.parent().context("sem pasta")?;
    // A link in the repository could lead out of the copy.
    let existing = parent
        .ancestors()
        .find(|folder| fs::symlink_metadata(folder).is_ok())
        .context("sem pasta")?;
    if !existing.canonicalize()?.starts_with(root) {
        bail!("fora da cópia");
    }
    fs::create_dir_all(parent)?;
    let content = fs::read(source)?;
    let mut file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if let Err(error) = file.write_all(&content) {
        drop(file);
        let _ = fs::remove_file(target);
        return Err(error.into());
    }
    fs::set_permissions(target, fs::metadata(source)?.permissions())?;
    Ok(())
}
