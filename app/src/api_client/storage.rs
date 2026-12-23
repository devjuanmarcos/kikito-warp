//! Files under `<project>/.kikito/api/`. Requests and environments are YAML meant to be committed;
//! `.local/` (history, captured values) is personal and ignored by git.
//!
//! Every function here does blocking I/O and must run off the main thread.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};

use super::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, Collection, Environment, Folder, HistoryEntry, RequestRef,
    StoredRequest, Variable,
};
use super::variables::ChainedValues;

pub(crate) const API_DIR: &str = ".kikito/api";
const LOCAL_DIR: &str = ".local";
const ENVIRONMENTS_DIR: &str = "environments";
const COLLECTION_FILE: &str = "collection.yaml";
const FOLDER_FILE: &str = "folder.yaml";
const HISTORY_FILE: &str = "history.json";
const VALUES_FILE: &str = "values.json";
pub(crate) const HISTORY_LIMIT: usize = 50;

#[derive(Debug, Serialize, Deserialize)]
struct CollectionFile {
    name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct FolderFile {
    name: String,
}

pub(crate) fn api_root(project: &Path) -> PathBuf {
    project.join(".kikito").join("api")
}

fn collection_dir(project: &Path, slug: &str) -> PathBuf {
    api_root(project).join(slug)
}

fn folder_dir(project: &Path, slug: &str, folder: &str) -> PathBuf {
    let mut dir = collection_dir(project, slug);
    for part in folder.split('/').filter(|part| !part.is_empty()) {
        dir.push(part);
    }
    dir
}

fn request_path(project: &Path, slug: &str, reference: &RequestRef) -> PathBuf {
    folder_dir(project, slug, &reference.folder).join(format!("{}.yaml", reference.file))
}

/// Collection shown before anything was saved: nothing is written until the first save.
pub(crate) fn default_collection(project_name: &str) -> Collection {
    let name = format!("{project_name} API");
    let mut base = Environment::new(BASE_ENVIRONMENT_ID, "Base");
    base.variables.push(Variable {
        name: "baseUrl".to_owned(),
        value: "http://localhost:3000".to_owned(),
        ..Default::default()
    });
    let mut local = Environment::new("local", "Local");
    local.color = Some("#5FCB8E".to_owned());
    Collection {
        slug: slugify(&name),
        name,
        folders: vec![Folder {
            path: String::new(),
            name: String::new(),
            requests: Vec::new(),
        }],
        environments: vec![base, local],
    }
}

/// Loads the first collection under `.kikito/api/`, or the unsaved default when there is none.
pub(crate) fn load_collection(project: &Path, project_name: &str) -> Result<Collection> {
    let root = api_root(project);
    let mut candidates: Vec<PathBuf> = match fs::read_dir(&root) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.join(COLLECTION_FILE).is_file())
            .collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error).with_context(|| format!("lendo {}", root.display())),
    };
    candidates.sort();
    let Some(dir) = candidates.into_iter().next() else {
        return Ok(default_collection(project_name));
    };
    let slug = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| anyhow!("pasta de coleção inválida"))?;
    let file: CollectionFile = read_yaml(&dir.join(COLLECTION_FILE))?;
    let mut folders = Vec::new();
    collect_folders(&dir, "", &mut folders)?;
    let environments = load_environments(&dir.join(ENVIRONMENTS_DIR))?;
    Ok(Collection {
        name: file.name,
        slug,
        folders,
        environments,
    })
}

fn collect_folders(dir: &Path, relative: &str, out: &mut Vec<Folder>) -> Result<()> {
    let mut requests = Vec::new();
    let mut subdirs = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("lendo {}", dir.display()))? {
        let path = entry?.path();
        let Some(file_name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if path.is_dir() {
            let skip = relative.is_empty() && file_name == ENVIRONMENTS_DIR;
            if !skip && !file_name.starts_with('.') {
                subdirs.push(file_name);
            }
            continue;
        }
        let Some(stem) = file_name.strip_suffix(".yaml") else {
            continue;
        };
        if stem == "collection" || stem == "folder" {
            continue;
        }
        match read_yaml::<ApiRequest>(&path) {
            Ok(request) => requests.push(StoredRequest {
                reference: RequestRef::new(relative, stem),
                request,
            }),
            Err(error) => log::warn!("Requisição ignorada em {}: {error:#}", path.display()),
        }
    }
    sort_requests(&mut requests);
    let name = if relative.is_empty() {
        String::new()
    } else {
        read_yaml::<FolderFile>(&dir.join(FOLDER_FILE))
            .map(|file| file.name)
            .unwrap_or_else(|_| relative.rsplit('/').next().unwrap_or(relative).to_owned())
    };
    out.push(Folder {
        path: relative.to_owned(),
        name,
        requests,
    });
    subdirs.sort();
    for subdir in subdirs {
        let child = if relative.is_empty() {
            subdir.clone()
        } else {
            format!("{relative}/{subdir}")
        };
        collect_folders(&dir.join(&subdir), &child, out)?;
    }
    Ok(())
}

pub(crate) fn sort_requests(requests: &mut [StoredRequest]) {
    requests.sort_by(|a, b| {
        let key = |stored: &StoredRequest| {
            (
                stored.request.seq.unwrap_or(i32::MAX),
                stored.request.name.to_lowercase(),
            )
        };
        key(a).cmp(&key(b))
    });
}

fn load_environments(dir: &Path) -> Result<Vec<Environment>> {
    let mut environments = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries {
            let path = entry?.path();
            let Some(stem) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_suffix(".yaml"))
                .map(str::to_owned)
            else {
                continue;
            };
            match read_yaml::<Environment>(&path) {
                Ok(mut environment) => {
                    environment.id = stem;
                    environments.push(environment);
                }
                Err(error) => log::warn!(
                    "Conjunto de variáveis ignorado em {}: {error:#}",
                    path.display()
                ),
            }
        }
    }
    if !environments.iter().any(Environment::is_base) {
        environments.push(Environment::new(BASE_ENVIRONMENT_ID, "Base"));
    }
    sort_environments(&mut environments);
    Ok(environments)
}

/// Base first, then by name.
pub(crate) fn sort_environments(environments: &mut [Environment]) {
    environments.sort_by(|a, b| {
        (!a.is_base(), a.name.to_lowercase()).cmp(&(!b.is_base(), b.name.to_lowercase()))
    });
}

/// Creates `collection.yaml` and the `.gitignore` for `.local/` when missing.
fn ensure_collection(project: &Path, collection: &CollectionInfo) -> Result<()> {
    let root = api_root(project);
    fs::create_dir_all(root.join(LOCAL_DIR))?;
    let gitignore = root.join(".gitignore");
    if !gitignore.exists() {
        fs::write(&gitignore, format!("{LOCAL_DIR}/\n"))?;
    }
    let dir = collection_dir(project, &collection.slug);
    fs::create_dir_all(&dir)?;
    let file = dir.join(COLLECTION_FILE);
    if !file.exists() {
        write_yaml(
            &file,
            &CollectionFile {
                name: collection.name.clone(),
            },
        )?;
    }
    Ok(())
}

/// Identity of a collection, enough to write into it from a background task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CollectionInfo {
    pub(crate) name: String,
    pub(crate) slug: String,
}

impl From<&Collection> for CollectionInfo {
    fn from(collection: &Collection) -> Self {
        Self {
            name: collection.name.clone(),
            slug: collection.slug.clone(),
        }
    }
}

pub(crate) fn save_request(
    project: &Path,
    collection: &CollectionInfo,
    reference: &RequestRef,
    request: &ApiRequest,
) -> Result<()> {
    ensure_collection(project, collection)?;
    let path = request_path(project, &collection.slug, reference);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    write_yaml(&path, request)
}

pub(crate) fn delete_request(
    project: &Path,
    collection: &CollectionInfo,
    reference: &RequestRef,
) -> Result<()> {
    let path = request_path(project, &collection.slug, reference);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removendo {}", path.display())),
    }
}

/// Creates a folder under `parent` and returns its relative path.
pub(crate) fn create_folder(
    project: &Path,
    collection: &CollectionInfo,
    parent: &str,
    name: &str,
) -> Result<String> {
    ensure_collection(project, collection)?;
    let parent_dir = folder_dir(project, &collection.slug, parent);
    let slug = unique_name(&parent_dir, &slugify(name), "");
    let dir = parent_dir.join(&slug);
    fs::create_dir_all(&dir)?;
    write_yaml(
        &dir.join(FOLDER_FILE),
        &FolderFile {
            name: name.to_owned(),
        },
    )?;
    Ok(if parent.is_empty() {
        slug
    } else {
        format!("{parent}/{slug}")
    })
}

/// File stem for a new request named `name` in `folder` that does not collide with existing ones.
pub(crate) fn new_request_file(
    project: &Path,
    collection: &CollectionInfo,
    folder: &str,
    name: &str,
) -> String {
    let dir = folder_dir(project, &collection.slug, folder);
    unique_name(&dir, &slugify(name), ".yaml")
}

fn unique_name(dir: &Path, base: &str, extension: &str) -> String {
    let taken = |candidate: &str| dir.join(format!("{candidate}{extension}")).exists();
    if !taken(base) && base != "collection" && base != "folder" && base != ENVIRONMENTS_DIR {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_owned())
}

pub(crate) fn save_environment(
    project: &Path,
    collection: &CollectionInfo,
    environment: &Environment,
) -> Result<()> {
    ensure_collection(project, collection)?;
    let dir = collection_dir(project, &collection.slug).join(ENVIRONMENTS_DIR);
    fs::create_dir_all(&dir)?;
    write_yaml(&dir.join(format!("{}.yaml", environment.id)), environment)
}

pub(crate) fn delete_environment(
    project: &Path,
    collection: &CollectionInfo,
    id: &str,
) -> Result<()> {
    if id == BASE_ENVIRONMENT_ID {
        return Err(anyhow!("o conjunto Base não pode ser excluído"));
    }
    let path = collection_dir(project, &collection.slug)
        .join(ENVIRONMENTS_DIR)
        .join(format!("{id}.yaml"));
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removendo {}", path.display())),
    }
}

/// Writes every request and environment of `collection`, for imports.
pub(crate) fn save_collection(project: &Path, collection: &Collection) -> Result<()> {
    let info = CollectionInfo::from(collection);
    ensure_collection(project, &info)?;
    for folder in &collection.folders {
        if !folder.path.is_empty() {
            let dir = folder_dir(project, &info.slug, &folder.path);
            fs::create_dir_all(&dir)?;
            write_yaml(
                &dir.join(FOLDER_FILE),
                &FolderFile {
                    name: folder.name.clone(),
                },
            )?;
        }
        for stored in &folder.requests {
            save_request(project, &info, &stored.reference, &stored.request)?;
        }
    }
    for environment in &collection.environments {
        save_environment(project, &info, environment)?;
    }
    Ok(())
}

pub(crate) fn load_history(project: &Path) -> Vec<HistoryEntry> {
    read_json(&api_root(project).join(LOCAL_DIR).join(HISTORY_FILE)).unwrap_or_default()
}

/// Prepends `entry` and keeps the newest [`HISTORY_LIMIT`] entries; returns the new history.
pub(crate) fn append_history(project: &Path, entry: HistoryEntry) -> Result<Vec<HistoryEntry>> {
    let mut history = load_history(project);
    history.insert(0, entry);
    history.truncate(HISTORY_LIMIT);
    let dir = api_root(project).join(LOCAL_DIR);
    fs::create_dir_all(&dir)?;
    ensure_gitignore(project)?;
    fs::write(dir.join(HISTORY_FILE), serde_json::to_vec_pretty(&history)?)?;
    Ok(history)
}

pub(crate) fn load_chained_values(project: &Path) -> ChainedValues {
    read_json(&api_root(project).join(LOCAL_DIR).join(VALUES_FILE)).unwrap_or_default()
}

pub(crate) fn save_chained_values(project: &Path, values: &ChainedValues) -> Result<()> {
    let dir = api_root(project).join(LOCAL_DIR);
    fs::create_dir_all(&dir)?;
    ensure_gitignore(project)?;
    fs::write(dir.join(VALUES_FILE), serde_json::to_vec_pretty(values)?)?;
    Ok(())
}

fn ensure_gitignore(project: &Path) -> Result<()> {
    let gitignore = api_root(project).join(".gitignore");
    if !gitignore.exists() {
        fs::write(&gitignore, format!("{LOCAL_DIR}/\n"))?;
    }
    Ok(())
}

fn read_yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| format!("lendo {}", path.display()))?;
    serde_yaml::from_str(&text).with_context(|| format!("YAML inválido em {}", path.display()))
}

fn write_yaml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_yaml::to_string(value)?;
    // serde_yaml 0.8 starts documents with `---`, which adds noise to every diff.
    let text = text.strip_prefix("---\n").unwrap_or(&text);
    fs::write(path, text).with_context(|| format!("gravando {}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Lowercase ASCII file name for `name`: accents folded, other characters become `-`.
pub(crate) fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for c in name.chars().flat_map(char::to_lowercase) {
        let folded = fold_accent(c);
        if folded.is_ascii_alphanumeric() {
            slug.push(folded);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-').to_owned();
    if slug.is_empty() {
        "requisicao".to_owned()
    } else {
        slug
    }
}

fn fold_accent(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
