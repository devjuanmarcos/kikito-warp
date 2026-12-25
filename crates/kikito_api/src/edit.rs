//! Edits an agent makes to a collection: many requests at once, without duplicating the ones that
//! are already there.
//!
//! Every function here does blocking I/O.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use crate::assertions;
use crate::model::{
    ApiRequest, BASE_ENVIRONMENT_ID, BodyKind, ChainedSource, Collection, ENVIRONMENT_COLORS,
    Environment, Folder, HttpMethod, KeyValue, RequestAuth, RequestBody, RequestRef, StoredRequest,
    Variable, VariableKind,
};
use crate::routes::{route_key, to_url};
use crate::secrets::{Vault, has_token, is_secret_name, names_used};
use crate::storage::{self, API_DIR, CollectionInfo};
use crate::variables::{ChainedValues, Segment, segments};

/// What to do to one request; fields left out keep what the request has.
#[derive(Clone, Debug, Default)]
pub struct RequestEdit {
    /// `folder/file` of the request to change. Without it the route decides which one it is.
    pub key: Option<String>,
    /// Names or paths, `/`-separated.
    pub folder: Option<String>,
    pub name: Option<String>,
    pub method: Option<HttpMethod>,
    pub url: Option<String>,
    pub params: Option<Vec<KeyValue>>,
    pub headers: Option<Vec<KeyValue>>,
    pub auth: Option<RequestAuth>,
    pub body: Option<RequestBody>,
    pub tests: Option<String>,
    /// Another example of a route that is already there, told apart by its name.
    pub separate: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VariableEdit {
    pub name: String,
    pub value: Option<String>,
    pub secret: bool,
    /// The source request as [`find_request`] takes it.
    pub from: Option<ChainedSource>,
}

#[derive(Clone, Debug, Default)]
pub struct EnvironmentEdit {
    /// Name or id; created when there is none.
    pub name: String,
    pub color: Option<String>,
    pub variables: Vec<VariableEdit>,
}

/// How an edit treats a request that already exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Existing {
    /// Takes every field of the edit.
    #[default]
    Update,
    /// Only fills in what is empty, for imports.
    Fill,
}

#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub requests: Vec<RequestEdit>,
    pub environments: Vec<EnvironmentEdit>,
    pub existing: Existing,
    /// Agent shown next to the requests it creates.
    pub created_by: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Updated,
    Unchanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub reference: RequestRef,
    pub name: String,
    pub method: HttpMethod,
    pub url: String,
    pub change: Change,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub collection: CollectionInfo,
    pub is_new_collection: bool,
    pub requests: Vec<Saved>,
    /// `(name, change)`.
    pub environments: Vec<(String, Change)>,
    /// Secret variables whose value went to `.local`.
    pub stored_secrets: Vec<String>,
    /// Secret variables that still have no value.
    pub empty_secrets: Vec<String>,
    /// Variables the saved requests use and no environment defines.
    pub undefined: Vec<String>,
    pub notes: Vec<String>,
}

fn project_name(project: &Path) -> String {
    project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "projeto".to_owned())
}

fn describe(collections: &[CollectionInfo]) -> String {
    let names: Vec<String> = collections
        .iter()
        .map(|collection| format!("«{}» ({})", collection.name, collection.slug))
        .collect();
    names.join(", ")
}

/// The collection called `wanted`, by name or folder, or the only one there is. `None` when the
/// project does not have it yet.
fn find_collection(project: &Path, wanted: Option<&str>) -> Result<Option<Collection>> {
    let collections = storage::list_collections(project)?;
    let info = match wanted {
        Some(wanted) => collections.iter().find(|info| {
            info.slug == wanted || info.name.to_lowercase() == wanted.trim().to_lowercase()
        }),
        None if collections.len() > 1 => bail!(
            "o projeto tem mais de uma coleção: {}. Diga qual em collection",
            describe(&collections)
        ),
        None => collections.first(),
    };
    info.map(|info| {
        storage::load_collection_or_first(project, &project_name(project), Some(&info.slug))
    })
    .transpose()
}

/// Loads an existing collection: the one called `wanted`, or the only one there is.
pub fn open(project: &Path, wanted: Option<&str>) -> Result<Collection> {
    if let Some(collection) = find_collection(project, wanted)? {
        return Ok(collection);
    }
    let collections = storage::list_collections(project)?;
    match wanted {
        Some(wanted) if !collections.is_empty() => bail!(
            "não existe a coleção «{wanted}»; as do projeto são {}",
            describe(&collections)
        ),
        Some(_) | None => bail!(
            "{} ainda não tem coleção de API; crie uma com api_save ou api_import",
            project.display()
        ),
    }
}

fn open_or_new(project: &Path, wanted: Option<&str>) -> Result<(Collection, bool)> {
    if let Some(collection) = find_collection(project, wanted)? {
        return Ok((collection, false));
    }
    let mut collection = storage::default_collection(&project_name(project));
    if let Some(wanted) = wanted {
        collection.name = wanted.trim().to_owned();
        collection.slug = storage::file_stem(wanted);
    }
    let base = collection.slug.clone();
    let root = storage::api_root(project);
    collection.slug = std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|slug| !storage::is_reserved(slug) && !root.join(slug).exists())
        .unwrap_or(base);
    collection.environments.retain(Environment::is_base);
    Ok((collection, true))
}

/// The folder at `text`, given by path or by names.
pub fn find_folder<'a>(collection: &'a Collection, text: &str) -> Option<&'a Folder> {
    let mut found = collection.folders.iter().find(|f| f.path.is_empty())?;
    for part in text.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        found = child_folder(collection, &found.path, part)?;
    }
    Some(found)
}

fn child_folder<'a>(collection: &'a Collection, parent: &str, part: &str) -> Option<&'a Folder> {
    let children: Vec<&Folder> = collection
        .folders
        .iter()
        .filter(|folder| {
            !folder.path.is_empty()
                && folder.path.rsplit_once('/').map_or("", |(path, _)| path) == parent
        })
        .collect();
    let stem = |folder: &Folder| folder.path.rsplit('/').next().map(str::to_owned);
    children
        .iter()
        .find(|folder| stem(folder).as_deref() == Some(part))
        .or_else(|| {
            children
                .iter()
                .find(|folder| folder.name.to_lowercase() == part.to_lowercase())
        })
        .or_else(|| {
            children
                .iter()
                .find(|folder| stem(folder) == Some(storage::file_stem(part)))
        })
        .copied()
}

/// Path of the folder at `text`, adding to `collection` the ones that are missing.
fn folder_or_new(collection: &mut Collection, text: &str) -> String {
    let mut path = String::new();
    for part in text.split('/').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(folder) = child_folder(collection, &path, part) {
            path = folder.path.clone();
            continue;
        }
        let mut stem = storage::file_stem(part);
        if storage::is_reserved(&stem) {
            stem.push_str("-2");
        }
        path = if path.is_empty() {
            stem
        } else {
            format!("{path}/{stem}")
        };
        collection.folders.push(Folder {
            path: path.clone(),
            name: part.to_owned(),
            requests: Vec::new(),
        });
    }
    path
}

/// The request at `text`: its key (`folder/file`), its route (`GET /users/{id}`) or its name.
pub fn find_request<'a>(collection: &'a Collection, text: &str) -> Result<&'a StoredRequest> {
    let text = text.trim();
    let key = text.trim_end_matches(".yaml").trim_matches('/');
    if let Some(stored) = collection.request(&RequestRef::from_key(key)) {
        return Ok(stored);
    }
    let route = text
        .split_once(char::is_whitespace)
        .and_then(|(method, url)| Some(route_key(HttpMethod::parse(method)?, url)));
    let found: Vec<&StoredRequest> = collection
        .requests()
        .filter(|stored| match &route {
            Some(route) => route_key(stored.request.method, &stored.request.url) == *route,
            None => stored.request.name.to_lowercase() == text.to_lowercase(),
        })
        .collect();
    match found.as_slice() {
        [stored] => Ok(stored),
        [] => bail!(
            "não existe a requisição «{text}»; use a key que api_list devolve (pasta/arquivo), \
             \"GET /rota\" ou o nome"
        ),
        several => bail!(
            "«{text}» serve para {} requisições: {}. Use a key de uma delas",
            several.len(),
            keys(several)
        ),
    }
}

fn keys(requests: &[&StoredRequest]) -> String {
    let keys: Vec<String> = requests
        .iter()
        .map(|stored| stored.reference.key())
        .collect();
    keys.join(", ")
}

/// The environment called `text`, by name or id.
pub fn find_environment<'a>(collection: &'a Collection, text: &str) -> Result<&'a Environment> {
    collection
        .environment(text)
        .or_else(|| {
            collection
                .environments
                .iter()
                .find(|environment| environment.name.to_lowercase() == text.trim().to_lowercase())
        })
        .ok_or_else(|| {
            let names: Vec<&str> = collection
                .environments
                .iter()
                .map(|environment| environment.name.as_str())
                .collect();
            anyhow!(
                "não existe o ambiente «{text}»; os da coleção são {}",
                names.join(", ")
            )
        })
}

/// What a batch does, before anything is written.
struct Plan {
    before: Collection,
    after: Collection,
    secrets: ChainedValues,
    has_new_secrets: bool,
    report: Report,
}

/// Writes `batch` into the collection called `wanted`, created if needed. With `dry_run`, only
/// tells what would change.
pub fn save(project: &Path, wanted: Option<&str>, batch: &Batch, dry_run: bool) -> Result<Report> {
    storage::ensure_contained(project, &storage::api_root(project))?;
    // Checked before the lock, which already creates the folder.
    let draft = plan(project, wanted, batch)?;
    if dry_run {
        return Ok(draft.report);
    }
    let _guard = storage::updating(project);
    let plan = plan(project, wanted, batch)?;
    write(project, &plan)?;
    Ok(plan.report)
}

fn plan(project: &Path, wanted: Option<&str>, batch: &Batch) -> Result<Plan> {
    let (before, is_new_collection) = open_or_new(project, wanted)?;
    let mut after = before.clone();
    let mut secrets = storage::load_local_secrets(project);
    let known_secrets = secrets.clone();
    let mut notes = Vec::new();

    for edit in &batch.environments {
        edit_environment(&mut after, &mut secrets, edit, &mut notes)?;
    }

    let mut vault = Vault::new(&after, &secrets);
    for name in before
        .requests()
        .flat_map(|stored| names_used(&stored.request))
    {
        vault.reserve(&name);
    }
    let folders: Vec<Option<String>> = batch
        .requests
        .iter()
        .map(|edit| {
            edit.folder
                .as_deref()
                .map(|folder| folder_or_new(&mut after, folder))
        })
        .collect();
    let matches = match_requests(&before, &batch.requests, &folders)?;
    let mut saved = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for (index, (edit, folder)) in batch.requests.iter().zip(folders).enumerate() {
        let position = |error| anyhow!("requests[{index}]: {error}");
        let known = matches[index]
            .as_ref()
            .and_then(|reference| before.request(reference));
        let mut request = match known {
            Some(known) => merged(&known.request, edit, batch.existing),
            None => new_request(edit, batch.created_by.clone()).map_err(position)?,
        };
        check(&request).map_err(position)?;
        vault.protect(&mut request);
        let (reference, change) = match known {
            Some(known) => {
                if let Some(folder) = folder.filter(|folder| *folder != known.reference.folder) {
                    notes.push(format!(
                        "{} continua onde estava, e não em «{folder}»; para mudar de pasta use \
                         api_move",
                        known.reference.key()
                    ));
                }
                let change = if known.request == request {
                    Change::Unchanged
                } else {
                    Change::Updated
                };
                (known.reference.clone(), change)
            }
            None => {
                let folder = folder.unwrap_or_default();
                request.seq = next_seq(&after, &folder);
                let file = free_file(project, &after, &folder, &request.name);
                (RequestRef::new(folder, file), Change::Created)
            }
        };
        let (part, json) = match request.body.kind {
            BodyKind::Json => ("o corpo", request.body.content.as_str()),
            BodyKind::Graphql => ("variables", request.body.variables.as_str()),
            BodyKind::None | BodyKind::Text | BodyKind::Form => ("", ""),
        };
        if !is_json(json) {
            notes.push(format!(
                "{part} de {} não é um JSON válido",
                reference.key()
            ));
        }
        for name in names_used(&request) {
            if !used.contains(&name) {
                used.push(name);
            }
        }
        saved.push(Saved {
            reference: reference.clone(),
            name: request.name.clone(),
            method: request.method,
            url: request.url.clone(),
            change,
        });
        put_request(&mut after, StoredRequest { reference, request });
    }

    let mut new_secrets: Vec<String> = vault.created().to_vec();
    for name in &used {
        if is_secret_name(name) && !is_defined(&after, name) && !new_secrets.contains(name) {
            new_secrets.push(name.clone());
        }
    }
    let stored = vault.stored().to_vec();
    if !new_secrets.is_empty()
        && let Some(base) = after.environments.iter_mut().find(|env| env.is_base())
    {
        base.variables
            .extend(new_secrets.into_iter().map(|name| Variable {
                name,
                secret: true,
                ..Default::default()
            }));
    }
    for (name, value) in stored {
        secrets.set(BASE_ENVIRONMENT_ID, &name, value);
    }
    resolve_sources(&mut after)?;

    let sets_address = |environment: &Environment| environment.variable("baseUrl").is_some();
    let base_sets_address = batch.environments.iter().any(|edit| {
        edit.name.trim().eq_ignore_ascii_case("base")
            && edit.variables.iter().any(|v| v.name.trim() == "baseUrl")
    });
    let has_other_address = after
        .environments
        .iter()
        .any(|environment| !environment.is_base() && sets_address(environment));
    let is_address_unused = !used.is_empty() && !used.iter().any(|name| name == "baseUrl");
    let is_example = is_new_collection && !base_sets_address;
    if is_example && (has_other_address || is_address_unused) {
        // The example would make Base look like the environment to run with.
        if let Some(base) = after.environments.iter_mut().find(|env| env.is_base()) {
            base.variables.retain(|variable| variable.name != "baseUrl");
        }
    } else if is_example
        && let Some(address) = after
            .base_environment()
            .and_then(|base| base.variable("baseUrl"))
    {
        notes.push(format!(
            "baseUrl ficou com um valor de exemplo, {}; informe o endereço real em environments",
            address.value
        ));
    }

    let environments = after
        .environments
        .iter()
        .map(|environment| {
            let change = match before.environment(&environment.id) {
                _ if is_new_collection => Change::Created,
                None => Change::Created,
                Some(before) if before == environment => Change::Unchanged,
                Some(_) => Change::Updated,
            };
            (environment.name.clone(), change)
        })
        .collect();
    let (stored_secrets, empty_secrets) = secret_names(&after, &secrets);
    let undefined = used
        .into_iter()
        .filter(|name| !is_defined(&after, name))
        .collect();
    Ok(Plan {
        report: Report {
            collection: CollectionInfo::from(&after),
            is_new_collection,
            requests: saved,
            environments,
            stored_secrets,
            empty_secrets,
            undefined,
            notes,
        },
        has_new_secrets: secrets != known_secrets,
        before,
        after,
        secrets,
    })
}

/// Secret variables with and without a value in `.local`.
fn secret_names(collection: &Collection, secrets: &ChainedValues) -> (Vec<String>, Vec<String>) {
    collection
        .environments
        .iter()
        .flat_map(|environment| {
            environment
                .variables
                .iter()
                .filter(|variable| variable.secret)
                .map(|variable| {
                    let has_value = secrets.get(&environment.id, &variable.name).is_some();
                    (
                        has_value,
                        format!("{} ({})", variable.name, environment.name),
                    )
                })
        })
        .fold(
            (Vec::new(), Vec::new()),
            |(mut stored, mut empty), (has_value, name)| {
                if has_value {
                    stored.push(name);
                } else {
                    empty.push(name);
                }
                (stored, empty)
            },
        )
}

fn is_defined(collection: &Collection, name: &str) -> bool {
    collection
        .environments
        .iter()
        .any(|environment| environment.variable(name).is_some())
}

fn write(project: &Path, plan: &Plan) -> Result<()> {
    let info = &plan.report.collection;
    let dir = storage::folder_path(project, &info.slug, "");
    storage::ensure_contained(project, &dir)?;
    storage::ensure_collection(project, info)?;
    if plan.has_new_secrets {
        // First, so the files never refer to a value that was lost.
        storage::save_local_secrets(project, &plan.secrets)?;
    }
    let is_new = plan.report.is_new_collection;
    for folder in &plan.after.folders {
        let is_known = plan.before.folders.iter().any(|f| f.path == folder.path);
        if folder.path.is_empty() || (is_known && !is_new) {
            continue;
        }
        let dir = storage::folder_path(project, &info.slug, &folder.path);
        storage::ensure_contained(project, &dir)?;
        std::fs::create_dir_all(&dir).with_context(|| format!("criando {}", dir.display()))?;
        storage::rename_folder(project, &info.slug, &folder.path, &folder.name)?;
    }
    for environment in &plan.after.environments {
        if is_new || plan.before.environment(&environment.id) != Some(environment) {
            let file = storage::environment_file(project, info, &environment.id);
            storage::ensure_contained(project, &file)?;
            storage::save_environment(project, info, environment)?;
        }
    }
    for saved in &plan.report.requests {
        if saved.change == Change::Unchanged {
            continue;
        }
        if let Some(stored) = plan.after.request(&saved.reference) {
            let file = storage::request_file(project, &info.slug, &saved.reference);
            storage::ensure_contained(project, &file)?;
            storage::save_request(project, info, &saved.reference, &stored.request)?;
        }
    }
    Ok(())
}

/// Which existing request each edit is about. The whole batch is matched at once, the surest
/// matches first, so two edits never get the same request.
fn match_requests(
    collection: &Collection,
    edits: &[RequestEdit],
    folders: &[Option<String>],
) -> Result<Vec<Option<RequestRef>>> {
    let routes: Vec<(&StoredRequest, String)> = collection
        .requests()
        .map(|stored| {
            let route = route_key(stored.request.method, &stored.request.url);
            (stored, route)
        })
        .collect();
    let mut claimed: HashSet<RequestRef> = HashSet::new();
    let mut found: Vec<Option<RequestRef>> = vec![None; edits.len()];
    for (index, edit) in edits.iter().enumerate() {
        if let Some(key) = &edit.key {
            let reference = find_request(collection, key)
                .map_err(|error| anyhow!("requests[{index}]: {error}"))?
                .reference
                .clone();
            if !claimed.insert(reference.clone()) {
                bail!("requests[{index}]: «{key}» aparece duas vezes na mesma chamada");
            }
            found[index] = Some(reference);
        }
    }
    let route_of = |edit: &RequestEdit| {
        edit.url
            .as_deref()
            .map(|url| route_key(edit.method.unwrap_or_default(), url))
    };
    for (index, edit) in edits.iter().enumerate() {
        let (None, Some(name)) = (&found[index], &edit.name) else {
            continue;
        };
        let route = route_of(edit);
        let same = routes.iter().find(|(stored, known)| {
            !claimed.contains(&stored.reference)
                && stored.request.name.to_lowercase() == name.trim().to_lowercase()
                && route.as_ref().is_none_or(|route| route == known)
                && folders[index]
                    .as_ref()
                    .is_none_or(|folder| *folder == stored.reference.folder)
        });
        if let Some((stored, _)) = same {
            claimed.insert(stored.reference.clone());
            found[index] = Some(stored.reference.clone());
        }
    }
    for (index, edit) in edits.iter().enumerate() {
        if found[index].is_some() || edit.separate {
            continue;
        }
        let Some(route) = route_of(edit) else {
            continue;
        };
        let same: Vec<&StoredRequest> = routes
            .iter()
            .filter(|(stored, known)| *known == route && !claimed.contains(&stored.reference))
            .map(|(stored, _)| *stored)
            .collect();
        match same.as_slice() {
            [] => {}
            [stored] => {
                claimed.insert(stored.reference.clone());
                found[index] = Some(stored.reference.clone());
            }
            several => bail!(
                "requests[{index}]: já existem {} requisições para {route}: {}. Passe key para \
                 alterar uma delas ou separate: true para criar outra",
                several.len(),
                keys(several)
            ),
        }
    }
    Ok(found)
}

fn new_request(edit: &RequestEdit, created_by: Option<String>) -> Result<ApiRequest> {
    let url = edit
        .url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .ok_or_else(|| match &edit.name {
            Some(name) => anyhow!("não existe «{name}»; para criá-la informe url"),
            None => anyhow!("informe url (requisição nova) ou key (requisição existente)"),
        })?;
    let method = edit.method.unwrap_or_default();
    let url = to_url(url);
    let name = edit
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map_or_else(
            || format!("{} {}", method.as_str(), crate::format::url_path(&url)),
            str::to_owned,
        );
    Ok(ApiRequest {
        name,
        method,
        url,
        seq: None,
        params: edit.params.clone().unwrap_or_default(),
        headers: edit.headers.clone().unwrap_or_default(),
        auth: edit.auth.clone().unwrap_or_default(),
        body: edit.body.clone().unwrap_or_default(),
        tests: edit.tests.clone().unwrap_or_default(),
        created_by,
    })
}

fn merged(known: &ApiRequest, edit: &RequestEdit, existing: Existing) -> ApiRequest {
    let mut request = known.clone();
    match existing {
        Existing::Update => {
            if let Some(name) = edit.name.as_deref().filter(|name| !name.trim().is_empty()) {
                request.name = name.trim().to_owned();
            }
            if let Some(method) = edit.method {
                request.method = method;
            }
            if let Some(url) = edit.url.as_deref() {
                request.url = to_url(url);
            }
            if let Some(params) = &edit.params {
                request.params = params.clone();
            }
            if let Some(headers) = &edit.headers {
                request.headers = headers.clone();
            }
            if let Some(auth) = &edit.auth {
                request.auth = auth.clone();
            }
            if let Some(body) = &edit.body {
                request.body = body.clone();
            }
            if let Some(tests) = &edit.tests {
                request.tests = tests.clone();
            }
        }
        Existing::Fill => {
            fill(&mut request.params, edit.params.as_deref());
            fill(&mut request.headers, edit.headers.as_deref());
            if request.auth.is_none() {
                request.auth = edit.auth.clone().unwrap_or_default();
            }
            if request.body.content.is_empty() {
                request.body = edit.body.clone().unwrap_or(request.body);
            }
            if request.tests.is_empty() {
                request.tests = edit.tests.clone().unwrap_or_default();
            }
        }
    }
    request
}

fn fill(fields: &mut Vec<KeyValue>, more: Option<&[KeyValue]>) {
    for field in more.unwrap_or_default() {
        if !fields
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&field.name))
        {
            fields.push(field.clone());
        }
    }
}

/// The tab edits parameters and headers as one line each, so they have to fit in one.
fn check(request: &ApiRequest) -> Result<()> {
    if request.name.contains(['\n', '\r']) || request.url.contains(['\n', '\r']) {
        bail!("name e url precisam caber em uma linha");
    }
    for param in &request.params {
        if param.name.trim().is_empty() || param.name.contains(['=', '\n', '\r']) {
            bail!("parâmetro com nome inválido: «{}»", param.name);
        }
    }
    for header in &request.headers {
        let is_valid = !header.name.is_empty()
            && header
                .name
                .chars()
                .all(|c| c.is_ascii_graphic() && !matches!(c, ':' | '"' | '(' | ')' | ','));
        if !is_valid {
            bail!("cabeçalho com nome inválido: «{}»", header.name);
        }
    }
    let multiline = request
        .params
        .iter()
        .chain(&request.headers)
        .find(|field| field.value.contains(['\n', '\r']));
    if let Some(field) = multiline {
        bail!("o valor de «{}» precisa caber em uma linha", field.name);
    }
    if let Some((line, error)) = assertions::syntax_errors(&request.tests).first() {
        bail!(
            "asserção inválida em tests: «{line}» ({error}). Veja os exemplos em kikito_guia, tópico api"
        );
    }
    Ok(())
}

fn is_json(text: &str) -> bool {
    let sample: String = segments(text)
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => text,
            Segment::Variable(_) => "0".to_owned(),
        })
        .collect();
    text.trim().is_empty() || serde_json::from_str::<Value>(&sample).is_ok()
}

/// Requests go in the order they come, unless the folder is sorted by name.
fn next_seq(collection: &Collection, folder: &str) -> Option<i32> {
    let requests = collection
        .folders
        .iter()
        .find(|known| known.path == folder)
        .map(|folder| folder.requests.as_slice())
        .unwrap_or_default();
    let last = requests
        .iter()
        .filter_map(|stored| stored.request.seq)
        .max();
    match last {
        Some(last) => Some(last.saturating_add(1)),
        None => requests.is_empty().then_some(1),
    }
}

fn free_file(project: &Path, collection: &Collection, folder: &str, name: &str) -> String {
    let base = storage::file_stem(name);
    std::iter::once(base.clone())
        .chain((2..).map(|n| format!("{base}-{n}")))
        .find(|file| {
            let reference = RequestRef::new(folder, file.clone());
            // A file may be there without being listed, when its YAML has an error.
            !storage::is_reserved(file)
                && collection.request(&reference).is_none()
                && !storage::request_file(project, &collection.slug, &reference).exists()
        })
        .unwrap_or(base)
}

fn put_request(collection: &mut Collection, stored: StoredRequest) {
    let Some(folder) = collection
        .folders
        .iter_mut()
        .find(|folder| folder.path == stored.reference.folder)
    else {
        return;
    };
    match folder
        .requests
        .iter_mut()
        .find(|known| known.reference == stored.reference)
    {
        Some(known) => *known = stored,
        None => folder.requests.push(stored),
    }
}

fn edit_environment(
    collection: &mut Collection,
    secrets: &mut ChainedValues,
    edit: &EnvironmentEdit,
    notes: &mut Vec<String>,
) -> Result<()> {
    let name = edit.name.trim();
    if name.is_empty() {
        bail!("environments: todo ambiente precisa de name (use \"Base\" para o compartilhado)");
    }
    if let Some(color) = &edit.color {
        let is_hex = color.strip_prefix('#').is_some_and(|digits| {
            digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())
        });
        if !is_hex {
            bail!("cor inválida em «{name}»: «{color}». Use #RRGGBB");
        }
    }
    let known = find_environment(collection, name)
        .ok()
        .map(|environment| environment.id.clone());
    let id = known.unwrap_or_else(|| {
        let base = storage::file_stem(name);
        let id = std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| !storage::is_reserved(id) && collection.environment(id).is_none())
            .unwrap_or(base);
        let mut environment = Environment::new(id.clone(), name);
        let color = ENVIRONMENT_COLORS[collection.environments.len() % ENVIRONMENT_COLORS.len()];
        environment.color = Some(color.to_owned());
        collection.environments.push(environment);
        id
    });
    let Some(environment) = collection.environments.iter_mut().find(|env| env.id == id) else {
        return Ok(());
    };
    if let Some(color) = &edit.color {
        environment.color = Some(color.clone());
    }
    for variable in &edit.variables {
        edit_variable(environment, secrets, variable, notes)?;
    }
    storage::sort_environments(&mut collection.environments);
    Ok(())
}

fn edit_variable(
    environment: &mut Environment,
    secrets: &mut ChainedValues,
    edit: &VariableEdit,
    notes: &mut Vec<String>,
) -> Result<()> {
    let name = edit.name.trim();
    let is_name = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !is_name {
        bail!("nome de variável inválido: «{name}». Use letras, números, _, - e .");
    }
    let known = environment.variable(name).cloned();
    let was_secret = known.as_ref().is_some_and(|known| known.secret);
    let value = edit.value.as_deref().filter(|value| !value.is_empty());
    let looks_secret = value.is_some_and(|value| is_secret_name(name) || has_token(value));
    let variable = if let Some(from) = &edit.from {
        Variable {
            name: name.to_owned(),
            from: Some(from.clone()),
            ..Default::default()
        }
    } else if edit.secret || was_secret || looks_secret {
        if let Some(value) = value {
            secrets.set(&environment.id, name, value.to_owned());
        }
        if !edit.secret && !was_secret {
            notes.push(format!(
                "«{name}» ({}) virou segredo: o valor ficou só neste computador, em \
                 {API_DIR}/.local",
                environment.name
            ));
        }
        Variable {
            name: name.to_owned(),
            secret: true,
            ..Default::default()
        }
    } else {
        Variable {
            value: match (&edit.value, known) {
                (Some(value), _) => value.clone(),
                (None, Some(known)) => return keep(environment, known),
                (None, None) => bail!("a variável «{name}» precisa de value, from ou secret: true"),
            },
            name: name.to_owned(),
            ..Default::default()
        }
    };
    keep(environment, variable)
}

fn keep(environment: &mut Environment, variable: Variable) -> Result<()> {
    match environment
        .variables
        .iter_mut()
        .find(|known| known.name == variable.name)
    {
        Some(known) => *known = variable,
        None => environment.variables.push(variable),
    }
    Ok(())
}

/// Replaces a route or a name in the source of the chained variables by the key of the request.
fn resolve_sources(collection: &mut Collection) -> Result<()> {
    let mut resolved = HashMap::new();
    for variable in collection
        .environments
        .iter()
        .flat_map(|env| &env.variables)
    {
        let Some(from) = &variable.from else {
            continue;
        };
        match find_request(collection, &from.request) {
            Ok(stored) => {
                resolved.insert(from.request.clone(), stored.reference.key());
            }
            Err(error) => bail!("variável «{}»: {error}", variable.name),
        }
    }
    for environment in &mut collection.environments {
        for from in environment
            .variables
            .iter_mut()
            .filter_map(|variable| variable.from.as_mut())
        {
            if let Some(key) = resolved.get(&from.request) {
                from.request = key.clone();
            }
        }
    }
    Ok(())
}

/// What to move or rename.
#[derive(Clone, Debug)]
pub enum Target {
    Collection,
    Folder(String),
    Request(String),
}

/// Moves `target` to the folder `to_folder` and calls it `new_name`; returns what happened.
pub fn relocate(
    project: &Path,
    wanted: Option<&str>,
    target: &Target,
    to_folder: Option<&str>,
    new_name: Option<&str>,
) -> Result<String> {
    let new_name = new_name.map(str::trim).filter(|name| !name.is_empty());
    if to_folder.is_none() && new_name.is_none() {
        bail!("informe to_folder, new_name ou os dois");
    }
    storage::ensure_contained(project, &storage::api_root(project))?;
    open(project, wanted)?;
    let _guard = storage::updating(project);
    let mut collection = open(project, wanted)?;
    let info = CollectionInfo::from(&collection);
    let folder_target = |collection: &mut Collection, folder: &str| -> Result<String> {
        let known = collection.folders.len();
        let path = folder_or_new(collection, folder);
        for folder in &collection.folders[known..] {
            let dir = storage::folder_path(project, &info.slug, &folder.path);
            storage::ensure_contained(project, &dir)?;
            std::fs::create_dir_all(&dir)?;
            storage::rename_folder(project, &info.slug, &folder.path, &folder.name)?;
        }
        storage::ensure_contained(project, &storage::folder_path(project, &info.slug, &path))?;
        Ok(path)
    };
    match target {
        Target::Collection => {
            let Some(name) = new_name.filter(|_| to_folder.is_none()) else {
                bail!("uma coleção só pode mudar de nome: use new_name, sem to_folder");
            };
            storage::rename_collection(project, &info.slug, name)?;
            Ok(format!("Coleção «{}» agora se chama «{name}».", info.name))
        }
        Target::Folder(folder) => {
            let from = existing_folder(&collection, folder)?.path.clone();
            let mut path = from.clone();
            if let Some(to) = to_folder {
                let parent = find_folder(&collection, to).map(|folder| folder.path.clone());
                let inside = format!("{from}/");
                if parent
                    .as_deref()
                    .is_some_and(|parent| parent == from || parent.starts_with(&inside))
                {
                    bail!("uma pasta não pode ir para dentro dela mesma");
                }
                let current = from.rsplit_once('/').map_or("", |(parent, _)| parent);
                if parent.as_deref() != Some(current) {
                    let parent = folder_target(&mut collection, to)?;
                    path = storage::move_folder(project, &info, &from, &parent)?;
                    follow(project, &info, &mut collection, |key| {
                        let rest = key.strip_prefix(&inside)?;
                        Some(format!("{path}/{rest}"))
                    })?;
                }
            }
            if let Some(name) = new_name {
                storage::rename_folder(project, &info.slug, &path, name)?;
            }
            Ok(format!(
                "Pasta «{from}» agora é «{path}»{}.",
                renamed(new_name)
            ))
        }
        Target::Request(request) => {
            let stored = find_request(&collection, request)?.clone();
            let from = stored.reference;
            let mut reference = from.clone();
            if let Some(to) = to_folder {
                let folder = folder_target(&mut collection, to)?;
                if folder != from.folder {
                    reference = storage::move_request(project, &info, &from, &folder)?;
                    let (old, new) = (from.key(), reference.key());
                    follow(project, &info, &mut collection, |key| {
                        (key == old).then(|| new.clone())
                    })?;
                }
            }
            if let Some(name) = new_name {
                let request = ApiRequest {
                    name: name.to_owned(),
                    ..stored.request
                };
                check(&request)?;
                storage::save_request(project, &info, &reference, &request)?;
            }
            Ok(format!(
                "Requisição «{}» agora é «{}»{}.",
                from.key(),
                reference.key(),
                renamed(new_name)
            ))
        }
    }
}

fn renamed(new_name: Option<&str>) -> String {
    new_name
        .map(|name| format!(", com o nome «{name}»"))
        .unwrap_or_default()
}

fn existing_folder<'a>(collection: &'a Collection, text: &str) -> Result<&'a Folder> {
    find_folder(collection, text)
        .filter(|folder| !folder.path.is_empty())
        .ok_or_else(|| {
            let folders: Vec<&str> = collection
                .folders
                .iter()
                .map(|folder| folder.path.as_str())
                .filter(|path| !path.is_empty())
                .collect();
            anyhow!(
                "não existe a pasta «{text}»; as da coleção são: {}",
                folders.join(", ")
            )
        })
}

/// Points the chained variables fed by a request to its new key.
fn follow(
    project: &Path,
    info: &CollectionInfo,
    collection: &mut Collection,
    new_key: impl Fn(&str) -> Option<String>,
) -> Result<()> {
    for environment in &mut collection.environments {
        let mut changed = false;
        for from in environment
            .variables
            .iter_mut()
            .filter_map(|variable| variable.from.as_mut())
        {
            if let Some(key) = new_key(&from.request) {
                from.request = key;
                changed = true;
            }
        }
        if changed {
            storage::save_environment(project, info, environment)?;
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct Deletion {
    pub whole_collection: bool,
    pub requests: Vec<String>,
    pub folders: Vec<String>,
    pub environments: Vec<String>,
    /// `(environment, variable)`.
    pub variables: Vec<(String, String)>,
}

/// Deletes from the collection, keeping the files in `.local/lixeira`. Without `confirmed` only
/// lists what would go. Returns the list and where the files went.
pub fn delete(
    project: &Path,
    wanted: Option<&str>,
    deletion: &Deletion,
    confirmed: bool,
) -> Result<(Vec<String>, Option<String>)> {
    storage::ensure_contained(project, &storage::api_root(project))?;
    let collection = open(project, wanted)?;
    let _guard = confirmed.then(|| storage::updating(project));
    let collection = if confirmed {
        open(project, wanted)?
    } else {
        collection
    };
    let info = CollectionInfo::from(&collection);
    let mut items = Vec::new();
    let mut paths = Vec::new();
    let mut secrets = storage::load_local_secrets(project);
    let mut forgets = false;
    let mut environments: Vec<Environment> = Vec::new();

    if deletion.whole_collection {
        items.push(format!(
            "coleção «{}» ({} requisições, {} ambientes)",
            info.name,
            collection.requests().count(),
            collection.environments.len()
        ));
        paths.push(storage::folder_path(project, &info.slug, ""));
    } else {
        for folder in &deletion.folders {
            let folder = existing_folder(&collection, folder)?;
            let inside = format!("{}/", folder.path);
            let count = collection
                .requests()
                .filter(|stored| stored.reference.key().starts_with(&inside))
                .count();
            items.push(format!("pasta «{}» ({count} requisições)", folder.path));
            paths.push(storage::folder_path(project, &info.slug, &folder.path));
        }
        for request in &deletion.requests {
            let stored = find_request(&collection, request)?;
            items.push(format!(
                "requisição «{}» ({} {})",
                stored.reference.key(),
                stored.request.method.as_str(),
                stored.request.url
            ));
            paths.push(storage::request_file(
                project,
                &info.slug,
                &stored.reference,
            ));
        }
        for name in &deletion.environments {
            let environment = find_environment(&collection, name)?;
            if environment.is_base() {
                bail!("o ambiente Base não pode ser excluído; exclua variáveis dele em variables");
            }
            items.push(format!(
                "ambiente «{}» ({} variáveis)",
                environment.name,
                environment.variables.len()
            ));
            forgets |= secrets.values.remove(&environment.id).is_some();
            paths.push(storage::environment_file(project, &info, &environment.id));
        }
        for (name, variable) in &deletion.variables {
            let environment = find_environment(&collection, name)?;
            if environment.variable(variable).is_none() {
                bail!("«{}» não tem a variável «{variable}»", environment.name);
            }
            items.push(format!("variável «{variable}» de «{}»", environment.name));
            forgets |= secrets.remove(&environment.id, variable);
            let position = environments
                .iter()
                .position(|known| known.id == environment.id)
                .unwrap_or_else(|| {
                    environments.push(environment.clone());
                    environments.len() - 1
                });
            environments[position]
                .variables
                .retain(|known| known.name != *variable);
        }
    }
    if items.is_empty() {
        bail!(
            "diga o que excluir: requests, folders, environments, variables ou \
             whole_collection: true"
        );
    }
    if !confirmed {
        return Ok((items, None));
    }
    // A request inside a folder that also goes is already gone with it.
    paths.sort();
    paths.dedup();
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    for path in paths {
        if !roots.iter().any(|root| path.starts_with(root)) {
            storage::ensure_contained(project, &path)?;
            roots.push(path);
        }
    }
    let trash = if roots.is_empty() {
        None
    } else {
        let trash = storage::new_trash(project)?;
        for path in &roots {
            storage::discard(project, &trash, path)?;
        }
        Some(format!("{API_DIR}/{trash}"))
    };
    for environment in &environments {
        if !deletion
            .environments
            .iter()
            .any(|name| find_environment(&collection, name).is_ok_and(|e| e.id == environment.id))
        {
            storage::save_environment(project, &info, environment)?;
        }
    }
    if forgets {
        storage::save_local_secrets(project, &secrets)?;
    }
    if deletion.whole_collection {
        storage::forget_sessions(project, &info.slug, None)?;
    }
    for name in &deletion.environments {
        let environment = find_environment(&collection, name)?;
        storage::forget_sessions(project, &info.slug, Some(&environment.id))?;
    }
    Ok((items, trash))
}

/// Why each of `names` has no value in `environment`, with what to do about it.
pub fn explain_undefined(
    collection: &Collection,
    environment: &Environment,
    names: &[String],
) -> Vec<String> {
    names
        .iter()
        .map(|name| {
            let variable = environment.variable(name).or_else(|| {
                collection
                    .base_environment()
                    .and_then(|base| base.variable(name))
            });
            match variable.map(|variable| (variable.kind(), &variable.from)) {
                Some((VariableKind::Chained, Some(from))) => format!(
                    "{name}: vem da resposta de «{}»; execute essa requisição antes",
                    from.request
                ),
                Some((VariableKind::Secret, _)) => format!(
                    "{name}: segredo sem valor para agentes. Um valor digitado na aba API fica no \
                     Cofre e não é lido daqui; peça-o ao usuário e passe em variables, ou grave \
                     com api_save (environments, secret: true)"
                ),
                Some((VariableKind::Manual | VariableKind::Chained, _)) | None => {
                    let places = if environment.is_base() {
                        "Base".to_owned()
                    } else {
                        format!("«{}» nem em Base", environment.name)
                    };
                    format!(
                        "{name}: não existe em {places}; passe em variables ou crie com api_save \
                         (environments)"
                    )
                }
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
