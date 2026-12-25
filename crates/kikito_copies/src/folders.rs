use std::fs;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Folders that a command of the project creates again.
const REBUILT: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "vendor",
    "venv",
    ".venv",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".gradle",
    "__pycache__",
    ".pytest_cache",
];

pub(crate) fn is_rebuilt(path: &str) -> bool {
    path.split('/').any(|part| REBUILT.contains(&part))
}

/// Whether `path` is `folder` or is below it.
pub fn is_inside(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (comparable(path), comparable(folder));
    !folder.is_empty()
        && path
            .strip_prefix(folder.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn comparable(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.trim_start_matches(r"\\?\")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    } else {
        text.trim_end_matches('/').to_owned()
    }
}

/// The first repository below `folder`. Links are not followed.
pub(crate) fn nested_repository(folder: &Path) -> Result<Option<PathBuf>, std::io::Error> {
    let mut pending = vec![folder.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let name = entry.file_name();
            if name == ".git" {
                if directory != folder {
                    return Ok(Some(directory));
                }
            } else if entry.file_type()?.is_dir() && name != "node_modules" {
                pending.push(entry.path());
            }
        }
    }
    Ok(None)
}

/// The name of a program that runs from inside `folder`.
pub(crate) fn program_inside(folder: &Path) -> Option<String> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always),
    );
    system
        .processes()
        .values()
        .find(|process| process.cwd().is_some_and(|cwd| is_inside(cwd, folder)))
        .map(|process| process.name().to_string_lossy().into_owned())
}
