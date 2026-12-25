//! Which project a folder belongs to.

use std::path::{Path, PathBuf};

use crate::local_workspace::model::{ProjectId, WorkspaceModel};

pub(super) struct ProjectFolder {
    pub(super) id: ProjectId,
    pub(super) name: String,
    pub(super) folder: PathBuf,
}

pub(super) fn project_folders(model: &WorkspaceModel) -> Vec<ProjectFolder> {
    model
        .projects()
        .map(|project| ProjectFolder {
            id: project.id,
            name: project.name.clone(),
            folder: PathBuf::from(&project.path),
        })
        .collect()
}

/// The innermost project that holds `folder`.
pub(super) fn owner<'a>(folder: &Path, projects: &'a [ProjectFolder]) -> Option<&'a ProjectFolder> {
    let folder = comparable(folder);
    projects
        .iter()
        .map(|project| (comparable(&project.folder), project))
        .filter(|(root, _)| {
            !root.is_empty()
                && folder
                    .strip_prefix(root.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .max_by_key(|(root, _)| root.len())
        .map(|(_, project)| project)
}

fn comparable(folder: &Path) -> String {
    let text = folder.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/").trim_end_matches('/').to_lowercase()
    } else {
        text.trim_end_matches('/').to_owned()
    }
}

pub(super) fn folder_label(folder: &Path) -> String {
    folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy()
        .into_owned()
}
