//! Files under `<project>/.kikito/api/`. Requests and environments are YAML meant to be committed;
//! `.local/` (history, captured values) is personal and ignored by git.
//!
//! Every function here does blocking I/O and must run off the main thread.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};

use super::cookies::CookieStore;
use super::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, Collection, Environment, Folder, HistoryEntry, RequestRef,
    StoredRequest, Variable,
};
use super::oauth::TokenStore;
use super::session;
use super::variables::ChainedValues;

pub const API_DIR: &str = ".kikito/api";
const LOCAL_DIR: &str = ".local";
pub const ENVIRONMENTS_DIR: &str = "environments";
const COLLECTION_FILE: &str = "collection.yaml";
const FOLDER_FILE: &str = "folder.yaml";
const HISTORY_FILE: &str = "history.json";
const VALUES_FILE: &str = "values.json";
const SECRETS_FILE: &str = "secrets.json";
const TOKENS_FILE: &str = "tokens.json";
const COOKIES_FILE: &str = "cookies.json";
const LOCK_FILE: &str = "lock";
const TRASH_DIR: &str = "lixeira";
const MAX_FILE_STEM: usize = 80;
const UNREADABLE_HISTORY: &str = "history-ilegivel";
pub const HISTORY_LIMIT: usize = 50;

pub(crate) struct Updating {
    _file: Option<fs::File>,
    _thread: MutexGuard<'static, ()>,
}

/// Held while a file is read, changed and written back: saves run in parallel in the background,
/// and the app and the agents' MCP servers are separate processes.
pub(crate) fn updating(project: &Path) -> Updating {
    static UPDATING: Mutex<()> = Mutex::new(());
    let thread = UPDATING.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = api_root(project).join(LOCAL_DIR);
    let file = fs::create_dir_all(&dir)
        .and_then(|()| {
            fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join(LOCK_FILE))
        })
        .and_then(|file| file.lock().map(|()| file))
        .inspect_err(|error| log::warn!("Sem trava entre processos na pasta da API: {error}"))
        .ok();
    Updating {
        _file: file,
        _thread: thread,
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct CollectionFile {
    name: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct FolderFile {
    name: String,
}

pub fn api_root(project: &Path) -> PathBuf {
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
pub fn default_collection(project_name: &str) -> Collection {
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

/// Collections under `.kikito/api/`, in the order of their folders.
pub fn list_collections(project: &Path) -> Result<Vec<CollectionInfo>> {
    let dirs = collection_dirs(project)?;
    Ok(dirs
        .into_iter()
        .filter_map(|dir| {
            let slug = dir.file_name()?.to_string_lossy().into_owned();
            let name = read_yaml::<CollectionFile>(&dir.join(COLLECTION_FILE))
                .map_or_else(|_| slug.clone(), |file| file.name);
            Some(CollectionInfo { name, slug })
        })
        .collect())
}

fn collection_dirs(project: &Path) -> Result<Vec<PathBuf>> {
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
    Ok(candidates)
}

/// Loads the first collection under `.kikito/api/`, or the unsaved default when there is none.
pub fn load_collection(project: &Path, project_name: &str) -> Result<Collection> {
    load_collection_or_first(project, project_name, None)
}

/// [`load_collection`], except that the collection in the folder `slug` goes first.
pub fn load_collection_or_first(
    project: &Path,
    project_name: &str,
    slug: Option<&str>,
) -> Result<Collection> {
    let mut dirs = collection_dirs(project)?;
    let wanted = dirs
        .iter()
        .position(|dir| slug.is_some_and(|slug| dir.file_name().is_some_and(|name| name == slug)))
        .unwrap_or_default();
    if dirs.is_empty() {
        return Ok(default_collection(project_name));
    }
    let dir = dirs.swap_remove(wanted);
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

pub fn sort_requests(requests: &mut [StoredRequest]) {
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
pub fn sort_environments(environments: &mut [Environment]) {
    environments.sort_by(|a, b| {
        (!a.is_base(), a.name.to_lowercase()).cmp(&(!b.is_base(), b.name.to_lowercase()))
    });
}

/// Creates `collection.yaml` and the `.gitignore` for `.local/` when missing.
pub(crate) fn ensure_collection(project: &Path, collection: &CollectionInfo) -> Result<()> {
    let root = api_root(project);
    fs::create_dir_all(root.join(LOCAL_DIR))?;
    ensure_gitignore(project)?;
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
pub struct CollectionInfo {
    pub name: String,
    pub slug: String,
}

impl From<&Collection> for CollectionInfo {
    fn from(collection: &Collection) -> Self {
        Self {
            name: collection.name.clone(),
            slug: collection.slug.clone(),
        }
    }
}

pub fn save_request(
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

/// Saves edits that started from `known`. When the file has another version by now, returns it
/// and writes nothing.
pub fn update_request(
    project: &Path,
    collection: &CollectionInfo,
    reference: &RequestRef,
    known: Option<&ApiRequest>,
    request: &ApiRequest,
) -> Result<Option<ApiRequest>> {
    let _guard = updating(project);
    let path = request_path(project, &collection.slug, reference);
    if path.exists() {
        let current: ApiRequest = read_yaml(&path)?;
        if known != Some(&current) && current != *request {
            return Ok(Some(current));
        }
    }
    save_request(project, collection, reference, request)?;
    Ok(None)
}

pub fn delete_request(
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
pub fn create_folder(
    project: &Path,
    collection: &CollectionInfo,
    parent: &str,
    name: &str,
) -> Result<String> {
    ensure_collection(project, collection)?;
    let parent_dir = folder_dir(project, &collection.slug, parent);
    let slug = unique_name(&parent_dir, &file_stem(name), "");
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
pub fn new_request_file(
    project: &Path,
    collection: &CollectionInfo,
    folder: &str,
    name: &str,
) -> String {
    let dir = folder_dir(project, &collection.slug, folder);
    unique_name(&dir, &file_stem(name), ".yaml")
}

/// Names with a meaning of their own in this folder or, as devices, on Windows.
pub(crate) fn is_reserved(stem: &str) -> bool {
    let is_numbered_device = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    matches!(
        stem,
        "collection" | "folder" | ENVIRONMENTS_DIR | "con" | "prn" | "aux" | "nul"
    ) || is_numbered_device("com")
        || is_numbered_device("lpt")
}

fn unique_name(dir: &Path, base: &str, extension: &str) -> String {
    let taken = |candidate: &str| dir.join(format!("{candidate}{extension}")).exists();
    if !taken(base) && !is_reserved(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| base.to_owned())
}

pub fn save_environment(
    project: &Path,
    collection: &CollectionInfo,
    environment: &Environment,
) -> Result<()> {
    ensure_collection(project, collection)?;
    let dir = collection_dir(project, &collection.slug).join(ENVIRONMENTS_DIR);
    fs::create_dir_all(&dir)?;
    write_yaml(&dir.join(format!("{}.yaml", environment.id)), environment)
}

/// Saves what changed from `known` to `environment` on top of what the file has now, and returns
/// the result. An unreadable file is an error, never overwritten.
pub fn update_environment(
    project: &Path,
    collection: &CollectionInfo,
    known: Option<&Environment>,
    environment: &Environment,
) -> Result<Environment> {
    let _guard = updating(project);
    let path = environment_path(project, collection, &environment.id);
    let merged = if path.exists() {
        let mut current: Environment = read_yaml(&path)?;
        current.id = environment.id.clone();
        merge_environment(current, known, environment)
    } else {
        environment.clone()
    };
    save_environment(project, collection, &merged)?;
    Ok(merged)
}

fn merge_environment(
    mut current: Environment,
    known: Option<&Environment>,
    edited: &Environment,
) -> Environment {
    if known.is_none_or(|known| known.name != edited.name) {
        current.name = edited.name.clone();
    }
    if known.is_none_or(|known| known.color != edited.color) {
        current.color = edited.color.clone();
    }
    if let Some(known) = known {
        current.variables.retain(|variable| {
            known.variable(&variable.name).is_none() || edited.variable(&variable.name).is_some()
        });
    }
    for variable in &edited.variables {
        if known.and_then(|known| known.variable(&variable.name)) == Some(variable) {
            continue;
        }
        match current
            .variables
            .iter_mut()
            .find(|existing| existing.name == variable.name)
        {
            Some(existing) => *existing = variable.clone(),
            None => current.variables.push(variable.clone()),
        }
    }
    current
}

fn environment_path(project: &Path, collection: &CollectionInfo, id: &str) -> PathBuf {
    collection_dir(project, &collection.slug)
        .join(ENVIRONMENTS_DIR)
        .join(format!("{id}.yaml"))
}

pub fn delete_environment(project: &Path, collection: &CollectionInfo, id: &str) -> Result<()> {
    if id == BASE_ENVIRONMENT_ID {
        return Err(anyhow!("o conjunto Base não pode ser excluído"));
    }
    let _guard = updating(project);
    forget_sessions(project, &collection.slug, Some(id))?;
    let path = environment_path(project, collection, id);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("removendo {}", path.display())),
    }
}

/// Writes what `collection` has and `known` does not, for imports. Existing files stay as they
/// are, except for the variables added to their environment.
pub fn save_additions(project: &Path, known: &Collection, collection: &Collection) -> Result<()> {
    let info = CollectionInfo::from(collection);
    ensure_collection(project, &info)?;
    for folder in &collection.folders {
        if !folder.path.is_empty() {
            let dir = folder_dir(project, &info.slug, &folder.path);
            fs::create_dir_all(&dir)?;
            let file = dir.join(FOLDER_FILE);
            if !file.exists() {
                write_yaml(
                    &file,
                    &FolderFile {
                        name: folder.name.clone(),
                    },
                )?;
            }
        }
        for stored in &folder.requests {
            if known.request(&stored.reference).is_some() {
                continue;
            }
            // The file may be there without being listed, when its YAML has an error.
            let file = new_request_file(project, &info, &folder.path, &stored.reference.file);
            save_request(
                project,
                &info,
                &RequestRef::new(folder.path.clone(), file),
                &stored.request,
            )?;
        }
    }
    for environment in &collection.environments {
        let previous = known.environment(&environment.id);
        let is_saved = environment_path(project, &info, &environment.id).exists();
        if !is_saved || previous != Some(environment) {
            update_environment(project, &info, previous, environment)?;
        }
    }
    Ok(())
}

pub fn load_history(project: &Path) -> Vec<HistoryEntry> {
    read_json(&api_root(project).join(LOCAL_DIR).join(HISTORY_FILE)).unwrap_or_default()
}

/// Prepends `entry` and keeps the newest [`HISTORY_LIMIT`] entries; returns the new history.
pub fn append_history(project: &Path, entry: HistoryEntry) -> Result<Vec<HistoryEntry>> {
    let _guard = updating(project);
    let dir = api_root(project).join(LOCAL_DIR);
    let path = dir.join(HISTORY_FILE);
    let mut history: Vec<HistoryEntry> = match fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(history) => history,
            Err(error) => {
                let kept = unique_name(&dir, UNREADABLE_HISTORY, ".json");
                log::warn!("Histórico da API ilegível, guardado em {kept}.json: {error}");
                fs::rename(&path, dir.join(format!("{kept}.json")))?;
                Vec::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error).with_context(|| format!("lendo {}", path.display())),
    };
    history.insert(0, entry);
    history.truncate(HISTORY_LIMIT);
    fs::create_dir_all(&dir)?;
    ensure_gitignore(project)?;
    write_file(&path, &serde_json::to_vec_pretty(&history)?)?;
    Ok(history)
}

pub fn load_chained_values(project: &Path) -> ChainedValues {
    read_json(&api_root(project).join(LOCAL_DIR).join(VALUES_FILE)).unwrap_or_default()
}

/// Stores the `(variable, value)` pairs captured in an environment and returns every value.
pub fn save_captured(
    project: &Path,
    environment_id: &str,
    captured: Vec<(String, String)>,
) -> Result<ChainedValues> {
    let _guard = updating(project);
    let mut values = load_chained_values(project);
    for (name, value) in captured {
        values.set(environment_id, &name, value);
    }
    write_local(project, VALUES_FILE, &values)?;
    Ok(values)
}

/// Secrets agents stored for this project. The app keeps the ones typed by the user in the
/// system's secure storage instead.
pub fn load_local_secrets(project: &Path) -> ChainedValues {
    read_json(&api_root(project).join(LOCAL_DIR).join(SECRETS_FILE)).unwrap_or_default()
}

/// Changes the values of [`load_local_secrets`].
pub fn update_local_secrets(project: &Path, change: impl FnOnce(&mut ChainedValues)) -> Result<()> {
    let _guard = updating(project);
    let mut secrets = load_local_secrets(project);
    change(&mut secrets);
    save_local_secrets(project, &secrets)
}

pub(crate) fn save_local_secrets(project: &Path, secrets: &ChainedValues) -> Result<()> {
    write_local(project, SECRETS_FILE, secrets)
}

/// Tokens of the OAuth 2.0 logins.
pub fn load_tokens(project: &Path) -> TokenStore {
    read_json(&api_root(project).join(LOCAL_DIR).join(TOKENS_FILE)).unwrap_or_default()
}

/// Changes the tokens of [`load_tokens`] and returns them.
pub fn update_tokens(project: &Path, change: impl FnOnce(&mut TokenStore)) -> Result<TokenStore> {
    let _guard = updating(project);
    let mut tokens = load_tokens(project);
    change(&mut tokens);
    write_local(project, TOKENS_FILE, &tokens)?;
    Ok(tokens)
}

/// Cookies kept between requests.
pub fn load_cookies(project: &Path) -> CookieStore {
    read_json(&api_root(project).join(LOCAL_DIR).join(COOKIES_FILE)).unwrap_or_default()
}

/// Changes the cookies of [`load_cookies`] and returns them.
pub fn update_cookies(
    project: &Path,
    change: impl FnOnce(&mut CookieStore),
) -> Result<CookieStore> {
    let _guard = updating(project);
    let mut cookies = load_cookies(project);
    let before = cookies.clone();
    change(&mut cookies);
    cookies.retain(|_, jar| !jar.is_empty());
    if cookies != before {
        write_local(project, COOKIES_FILE, &cookies)?;
    }
    Ok(cookies)
}

/// Ends the sessions of an environment, or of the whole collection.
pub(crate) fn forget_sessions(project: &Path, slug: &str, environment: Option<&str>) -> Result<()> {
    let is_gone = |place: &str| match environment {
        Some(id) => place == session::place(slug, id),
        None => place.split_once('/').is_some_and(|(of, _)| of == slug),
    };
    let mut tokens = load_tokens(project);
    let before = tokens.len();
    tokens.retain(|place, _| !is_gone(place));
    if tokens.len() != before {
        write_local(project, TOKENS_FILE, &tokens)?;
    }
    let mut cookies = load_cookies(project);
    let before = cookies.len();
    cookies.retain(|place, _| !is_gone(place));
    if cookies.len() != before {
        write_local(project, COOKIES_FILE, &cookies)?;
    }
    Ok(())
}

fn write_local(project: &Path, file: &str, values: &impl Serialize) -> Result<()> {
    let dir = api_root(project).join(LOCAL_DIR);
    fs::create_dir_all(&dir)?;
    ensure_gitignore(project)?;
    let path = dir.join(file);
    write_file(&path, &serde_json::to_vec_pretty(values)?)?;
    #[cfg(unix)]
    fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    Ok(())
}

/// Keeps `.local/` out of git, also when the user has a `.gitignore` of their own there.
fn ensure_gitignore(project: &Path) -> Result<()> {
    let path = api_root(project).join(".gitignore");
    let mut text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).with_context(|| format!("lendo {}", path.display())),
    };
    if text
        .lines()
        .any(|line| line.trim().trim_matches('/') == LOCAL_DIR)
    {
        return Ok(());
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("{LOCAL_DIR}/\n"));
    fs::write(&path, text).with_context(|| format!("gravando {}", path.display()))
}

/// Changes whenever a file of `.kikito/api` does, whoever wrote it.
pub fn fingerprint(project: &Path) -> u64 {
    let root = api_root(project);
    let mut files = Vec::new();
    let mut pending = vec![root.clone()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (path, Ok(kind)) = (entry.path(), entry.file_type()) else {
                continue;
            };
            let name = entry.file_name();
            if kind.is_dir() {
                if dir.ends_with(LOCAL_DIR) && name == TRASH_DIR {
                    continue;
                }
                files.push((path.clone(), None));
                pending.push(path);
            } else if name != LOCK_FILE
                && path.extension().is_none_or(|extension| extension != "tmp")
                && let Ok(metadata) = entry.metadata()
            {
                files.push((path, Some((metadata.len(), metadata.modified().ok()))));
            }
        }
    }
    files.sort();
    let mut hasher = DefaultHasher::new();
    files.hash(&mut hasher);
    hasher.finish()
}

/// Requests and environments of a collection whose YAML cannot be read, each with the reason.
pub fn unreadable_files(project: &Path, slug: &str) -> Vec<(String, String)> {
    let dir = collection_dir(project, slug);
    let mut problems = Vec::new();
    let mut pending = vec![(dir, String::new())];
    while let Some((dir, relative)) = pending.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let name = name.to_string_lossy();
            let child = format!("{relative}{name}");
            if path.is_dir() {
                if !name.starts_with('.') {
                    pending.push((path, format!("{child}/")));
                }
                continue;
            }
            let error = match name.strip_suffix(".yaml") {
                None => continue,
                Some("collection") if relative.is_empty() => {
                    read_yaml::<CollectionFile>(&path).err()
                }
                Some("collection" | "folder") => continue,
                Some(_) if relative == format!("{ENVIRONMENTS_DIR}/") => {
                    read_yaml::<Environment>(&path).err()
                }
                Some(_) => read_yaml::<ApiRequest>(&path).err(),
            };
            if let Some(error) = error {
                problems.push((child, error.root_cause().to_string()));
            }
        }
    }
    problems.sort();
    problems
}

/// Fails when a link takes `path` out of the project's `.kikito/api`.
pub(crate) fn ensure_contained(project: &Path, path: &Path) -> Result<()> {
    let project = fs::canonicalize(project)
        .with_context(|| format!("pasta do projeto inválida: {}", project.display()))?;
    let existing = path
        .ancestors()
        .find(|ancestor| ancestor.exists())
        .ok_or_else(|| anyhow!("caminho inválido: {}", path.display()))?;
    let real = fs::canonicalize(existing)?;
    let root = api_root(&project);
    // Before the first save the closest folder that exists is above the root.
    if real.starts_with(&root) || root.starts_with(&real) && real.starts_with(&project) {
        return Ok(());
    }
    Err(anyhow!(
        "{} aponta para fora de {API_DIR} do projeto; nada foi gravado",
        path.display()
    ))
}

pub(crate) fn request_file(project: &Path, slug: &str, reference: &RequestRef) -> PathBuf {
    request_path(project, slug, reference)
}

pub(crate) fn folder_path(project: &Path, slug: &str, folder: &str) -> PathBuf {
    folder_dir(project, slug, folder)
}

pub(crate) fn environment_file(project: &Path, collection: &CollectionInfo, id: &str) -> PathBuf {
    environment_path(project, collection, id)
}

pub(crate) fn rename_collection(project: &Path, slug: &str, name: &str) -> Result<()> {
    write_yaml(
        &collection_dir(project, slug).join(COLLECTION_FILE),
        &CollectionFile {
            name: name.to_owned(),
        },
    )
}

pub(crate) fn rename_folder(project: &Path, slug: &str, folder: &str, name: &str) -> Result<()> {
    write_yaml(
        &folder_dir(project, slug, folder).join(FOLDER_FILE),
        &FolderFile {
            name: name.to_owned(),
        },
    )
}

/// Moves a request to another folder and returns where it went.
pub(crate) fn move_request(
    project: &Path,
    collection: &CollectionInfo,
    from: &RequestRef,
    folder: &str,
) -> Result<RequestRef> {
    let dir = folder_dir(project, &collection.slug, folder);
    fs::create_dir_all(&dir)?;
    let to = RequestRef::new(folder, unique_name(&dir, &from.file, ".yaml"));
    let source = request_path(project, &collection.slug, from);
    fs::rename(&source, request_path(project, &collection.slug, &to))
        .with_context(|| format!("movendo {}", source.display()))?;
    Ok(to)
}

/// Moves a folder, with all it has, into `parent` and returns its new path.
pub(crate) fn move_folder(
    project: &Path,
    collection: &CollectionInfo,
    from: &str,
    parent: &str,
) -> Result<String> {
    let dir = folder_dir(project, &collection.slug, parent);
    fs::create_dir_all(&dir)?;
    let name = unique_name(&dir, from.rsplit('/').next().unwrap_or(from), "");
    let source = folder_dir(project, &collection.slug, from);
    fs::rename(&source, dir.join(&name))
        .with_context(|| format!("movendo {}", source.display()))?;
    Ok(if parent.is_empty() {
        name
    } else {
        format!("{parent}/{name}")
    })
}

/// Creates the folder of one deletion and returns its path relative to `.kikito/api`.
pub(crate) fn new_trash(project: &Path) -> Result<String> {
    let trash = api_root(project).join(LOCAL_DIR).join(TRASH_DIR);
    fs::create_dir_all(&trash)?;
    ensure_gitignore(project)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let name = unique_name(&trash, &now.to_string(), "");
    fs::create_dir(trash.join(&name))?;
    Ok(format!("{LOCAL_DIR}/{TRASH_DIR}/{name}"))
}

/// Moves `path`, inside `.kikito/api`, into a folder made by [`new_trash`].
pub(crate) fn discard(project: &Path, trash: &str, path: &Path) -> Result<()> {
    let root = api_root(project);
    let target = root.join(trash).join(path.strip_prefix(&root)?);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(path, &target).with_context(|| format!("excluindo {}", path.display()))
}

fn read_yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text = fs::read_to_string(path).with_context(|| format!("lendo {}", path.display()))?;
    serde_yaml::from_str(&text).with_context(|| format!("YAML inválido em {}", path.display()))
}

fn write_yaml<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_yaml::to_string(value)?;
    // serde_yaml 0.8 starts documents with `---`, which adds noise to every diff.
    let text = text.strip_prefix("---\n").unwrap_or(&text);
    write_file(path, text.as_bytes())
}

/// Writes through a sibling file so a reader never sees half a document.
fn write_file(path: &Path, contents: &[u8]) -> Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let number = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = path.with_extension(format!("{}-{number}.tmp", std::process::id()));
    fs::write(&temporary, contents)
        .and_then(|()| fs::rename(&temporary, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
        .with_context(|| format!("gravando {}", path.display()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Lowercase ASCII file name for `name`: accents folded, other characters become `-`.
pub fn slugify(name: &str) -> String {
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

/// [`slugify`] short enough for a file name.
pub(crate) fn file_stem(name: &str) -> String {
    let mut stem = slugify(name);
    stem.truncate(MAX_FILE_STEM);
    stem.trim_end_matches('-').to_owned()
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
