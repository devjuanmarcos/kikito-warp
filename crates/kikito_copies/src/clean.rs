use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::folders::{is_inside, is_rebuilt, nested_repository, program_inside};
use crate::git::Git;
use crate::list::{WorkingCopy, changed_paths, listed};
use crate::saved::{Snapshot, discard, save};

/// Operations that Git left halfway keep work outside commits and files.
const HALFWAY: &[&str] = &[
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "rebase-merge",
    "rebase-apply",
];

/// What the user should know before a copy is cleaned.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Inspection {
    pub changed: usize,
    /// Files and folders that Git ignores, that no command creates again and that the main copy
    /// does not have alike. They are deleted for good.
    pub lost: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cleaned {
    /// Something was kept to be restored.
    pub saved: bool,
    /// The folder that could not be deleted, already out of the list of copies.
    pub leftover: Option<PathBuf>,
}

/// Checks that the copy can be cleaned and tells what would not come back.
pub fn inspect(project: &Path, folder: &Path) -> Result<Inspection> {
    let main = main_copy(project)?;
    let copy = cleanable(project, folder)?;
    let git = Git::at(&copy.folder);
    let status = git.text(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignored=matching",
    ])?;
    let (ignored, changed): (Vec<String>, Vec<String>) = {
        let changed = status
            .split('\0')
            .filter(|field| !field.starts_with("!! "))
            .collect::<Vec<_>>()
            .join("\0");
        let ignored = status
            .split('\0')
            .filter_map(|field| field.strip_prefix("!! "))
            .map(str::to_owned)
            .collect();
        (ignored, changed_paths(&changed))
    };
    Ok(Inspection {
        changed: changed.len(),
        lost: ignored
            .into_iter()
            .filter(|path| !is_rebuilt(path))
            .filter(|path| !same_file(&copy.folder.join(path), &main.join(path)))
            .collect(),
    })
}

/// Deletes the folder of a copy. What was not committed is kept first and the branch stays.
pub fn clean(project: &Path, folder: &Path) -> Result<Cleaned> {
    let main = main_copy(project)?;
    let copy = cleanable(project, folder)?;
    let private = PathBuf::from(Git::at(&copy.folder).line(&["rev-parse", "--absolute-git-dir"])?);
    let index = private.join("kikito-index");
    remove_file(&index)?;
    let snapshot = Snapshot::take(&copy.folder, &index)?;
    let removed = save(&main, &copy.folder, copy.branch.as_deref(), &snapshot).and_then(|id| {
        let leftover = remove(&main, &copy.folder, &index, &snapshot).inspect_err(|_| {
            if let Some(id) = &id {
                let _ = discard(&main, id);
            }
        })?;
        Ok(Cleaned {
            saved: id.is_some(),
            leftover,
        })
    });
    if removed.is_err() {
        let _ = fs::remove_file(&index);
    }
    removed
}

/// Deletes the folder and returns it when a part of it could not be deleted.
fn remove(
    main: &Path,
    folder: &Path,
    index: &Path,
    snapshot: &Snapshot,
) -> Result<Option<PathBuf>> {
    // Windows refuses to rename a folder in use, and no program finds it under the new name.
    let aside = free_name(folder)?;
    fs::rename(folder, &aside).context(
        "Algum programa está usando esta pasta. Feche-o e tente de novo; nada foi apagado.",
    )?;
    let removed = unchanged(&aside, index, snapshot).and_then(|()| unregister(main, folder));
    if let Err(error) = removed {
        fs::rename(&aside, folder).with_context(|| {
            format!(
                "Nada foi apagado, mas a cópia ficou com outro nome: {}",
                aside.display()
            )
        })?;
        return Err(error);
    }
    // `git worktree remove` would follow the junctions of Windows and empty the folders they
    // point to; this deletes only the links.
    Ok(fs::remove_dir_all(&aside).err().map(|_| aside))
}

fn unchanged(aside: &Path, index: &Path, snapshot: &Snapshot) -> Result<()> {
    if Snapshot::take(aside, index)? != *snapshot {
        bail!("Os arquivos mudaram durante a limpeza. Nada foi apagado; tente de novo.");
    }
    Ok(())
}

/// Takes a copy whose folder is gone out of the list of Git.
pub fn forget(project: &Path, folder: &Path) -> Result<()> {
    let main = main_copy(project)?;
    let copy = registered(project, folder)?;
    if !copy.missing {
        bail!("A pasta desta cópia existe.");
    }
    if copy.locked.is_some() {
        bail!("Esta cópia está travada. Ela pode estar em um disco que não está ligado agora.");
    }
    unregister(&main, &copy.folder)
}

fn unregister(main: &Path, folder: &Path) -> Result<()> {
    let folder = folder
        .to_str()
        .context("A pasta da cópia tem um nome fora do UTF-8.")?;
    Git::at(main).text(&["worktree", "remove", "--force", folder])?;
    Ok(())
}

pub(crate) fn main_copy(project: &Path) -> Result<PathBuf> {
    listed(project)?
        .into_iter()
        .next()
        .map(|copy| copy.folder)
        .context("O Git não listou nenhuma cópia deste projeto.")
}

pub(crate) fn registered(project: &Path, folder: &Path) -> Result<WorkingCopy> {
    let copy = listed(project)?
        .into_iter()
        .find(|copy| is_inside(&copy.folder, folder) && is_inside(folder, &copy.folder))
        .context("Esta cópia não está mais na lista do Git.")?;
    if copy.main {
        bail!("Esta é a pasta principal do projeto, não uma cópia.");
    }
    Ok(copy)
}

fn cleanable(project: &Path, folder: &Path) -> Result<WorkingCopy> {
    let copy = registered(project, folder)?;
    if copy.missing {
        bail!("A pasta desta cópia não existe mais.");
    }
    match copy.locked.as_deref() {
        Some("") => bail!("Esta cópia está travada."),
        Some(reason) => bail!("Esta cópia está travada: {reason}"),
        None => {}
    }
    if is_inside(project, &copy.folder) {
        bail!("Esta cópia é a pasta do projeto aberto.");
    }
    let git = Git::at(&copy.folder);
    let root = PathBuf::from(git.line(&["rev-parse", "--show-toplevel"])?);
    if !(is_inside(&root, &copy.folder) && is_inside(&copy.folder, &root)) {
        bail!("Esta pasta não é mais uma cópia do projeto.");
    }
    if is_halfway(&git)? {
        bail!("Há um merge, rebase ou parecido pela metade nesta cópia. Termine ou aborte antes.");
    }
    if git
        .line(&["config", "--type=bool", "--get", "core.sparseCheckout"])
        .is_ok_and(|value| value == "true")
    {
        bail!("Esta cópia tem só parte dos arquivos (sparse checkout), e isso não é suportado.");
    }
    if let Some(nested) = nested_repository(&copy.folder)
        .context("Não foi possível conferir todas as pastas desta cópia.")?
    {
        bail!(
            "Há outro repositório dentro desta cópia: {}. Mude-o de lugar antes.",
            nested.display()
        );
    }
    if let Some(program) = program_inside(&copy.folder) {
        bail!("O programa {program} está rodando nesta cópia. Feche-o antes.");
    }
    Ok(copy)
}

pub(crate) fn is_halfway(git: &Git) -> Result<bool> {
    let private = PathBuf::from(git.line(&["rev-parse", "--absolute-git-dir"])?);
    Ok(HALFWAY.iter().any(|name| private.join(name).exists()))
}

fn free_name(folder: &Path) -> Result<PathBuf> {
    let parent = folder
        .parent()
        .context("A cópia está na raiz de um disco.")?;
    (1..1000)
        .map(|number| parent.join(format!("~k{number}")))
        .find(|name| fs::symlink_metadata(name).is_err())
        .context("Há restos de limpezas demais ao lado desta cópia.")
}

fn same_file(left: &Path, right: &Path) -> bool {
    let size = |path: &Path| {
        fs::symlink_metadata(path)
            .ok()
            .filter(fs::Metadata::is_file)
            .map(|metadata| metadata.len())
    };
    let left_size = size(left);
    left_size.is_some()
        && left_size == size(right)
        && matches!((fs::read(left), fs::read(right)), (Ok(left), Ok(right)) if left == right)
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context("Não foi possível preparar a limpeza."),
    }
}
