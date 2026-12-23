//! Tools over the Claude artifacts and design systems linked to a Kikito project.

use std::path::{Path, PathBuf};

use chrono::Utc;
use kikito_designs::{
    Catalog, Design, DesignKind, ProjectDesigns, catalog_path, load_catalog, load_project,
    matches_project, normalize_url, save_catalog, update_project,
};
use serde_json::{Value, json};

use crate::tools::{ToolResult, string_arg};

fn project_property() -> Value {
    json!({
        "type": "string",
        "description": "Pasta do projeto. Padrão: o projeto do diretório onde o agente foi aberto.",
    })
}

fn artifacts_property(description: &str) -> Value {
    json!({
        "type": "array",
        "description": description,
        "items": {
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "Link https://claude.ai/… do artefato." },
                "title": { "type": "string" },
                "type": {
                    "type": "string",
                    "description": "Tipo do artefato: Design System, Design, Slides, Docs; vazio para página.",
                },
                "updated_at": { "type": "string", "description": "Data ISO 8601 da última alteração." },
            },
            "required": ["url"],
        },
    })
}

pub(crate) fn list_schema() -> Value {
    json!({ "type": "object", "properties": { "project": project_property() } })
}

pub(crate) fn sync_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "artifacts": artifacts_property("Artefatos da conta, como a sua ferramenta de artefatos os listou."),
            "append": {
                "type": "boolean",
                "description": "Soma à lista atual em vez de substituí-la; use da segunda parte em diante ao enviar em partes.",
            },
            "project": project_property(),
        },
        "required": ["artifacts"],
    })
}

pub(crate) fn link_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "artifacts": artifacts_property("Artefatos a vincular. Título e tipo são opcionais para os que já estão na lista."),
            "main": {
                "type": "string",
                "description": "Link do design system que passa a ser o principal do projeto.",
            },
            "project": project_property(),
        },
        "required": ["artifacts"],
    })
}

pub(crate) fn unlink_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "urls": { "type": "array", "items": { "type": "string" } },
            "project": project_property(),
        },
        "required": ["urls"],
    })
}

/// The given project, or the closest ancestor of the current directory that Kikito or git marks
/// as one.
pub(crate) fn project_folder(arguments: &Value) -> Result<PathBuf, String> {
    if let Some(project) = string_arg(arguments, "project") {
        let project = PathBuf::from(project);
        return if project.is_dir() {
            Ok(project)
        } else {
            Err(format!("pasta não encontrada: {}", project.display()))
        };
    }
    let current =
        std::env::current_dir().map_err(|err| format!("diretório atual inválido: {err}"))?;
    let home = catalog_path()
        .ok()
        .and_then(|path| path.ancestors().nth(2).map(Path::to_path_buf));
    Ok(project_root(&current, home.as_deref()))
}

/// The search stops at `home`, whose `.kikito` folder holds the account's listing.
pub(crate) fn project_root(current: &Path, home: Option<&Path>) -> PathBuf {
    current
        .ancestors()
        .take_while(|folder| Some(*folder) != home)
        .find(|folder| folder.join(".git").exists() || folder.join(".kikito").is_dir())
        .unwrap_or(current)
        .to_path_buf()
}

pub(crate) fn parse_artifacts(
    arguments: &Value,
    known: &Catalog,
) -> Result<(Vec<Design>, Vec<String>), String> {
    let items = arguments
        .get("artifacts")
        .and_then(Value::as_array)
        .ok_or("parâmetro obrigatório ausente: artifacts")?;
    let mut designs = Vec::new();
    let mut rejected = Vec::new();
    for item in items {
        let link = string_arg(item, "url").unwrap_or_default();
        let listed = normalize_url(link).and_then(|url| known.find(&url).cloned());
        let title = string_arg(item, "title")
            .map(str::to_owned)
            .or_else(|| listed.as_ref().map(|design| design.title.clone()))
            .unwrap_or_default();
        let kind = string_arg(item, "type")
            .map(DesignKind::from_type_title)
            .or_else(|| listed.as_ref().map(|design| design.kind))
            .unwrap_or_default();
        let updated_at = string_arg(item, "updated_at")
            .map(str::to_owned)
            .or_else(|| listed.and_then(|design| design.updated_at));
        match Design::new(link, &title, kind, updated_at) {
            Some(design) => designs.push(design),
            None => rejected.push(link.to_owned()),
        }
    }
    Ok((designs, rejected))
}

fn catalog() -> Result<(PathBuf, Catalog), String> {
    let path = catalog_path().map_err(|err| format!("{err:#}"))?;
    let catalog = load_catalog(&path).map_err(|err| format!("{err:#}"))?;
    Ok((path, catalog))
}

fn describe(design: &Design) -> Value {
    json!({
        "url": design.url,
        "title": design.title,
        "type": design.kind.label(),
        "updated_at": design.updated_at,
        "main": design.main,
    })
}

fn report(project: &Path, linked: &ProjectDesigns, catalog: &Catalog) -> Value {
    let name = project
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let suggestions: Vec<Value> = catalog
        .designs
        .iter()
        .filter(|design| !linked.contains(&design.url) && matches_project(&design.title, &name))
        .map(describe)
        .collect();
    json!({
        "project": project,
        "main_design_system": linked.main().map(describe),
        "linked": linked.designs.iter().map(describe).collect::<Vec<_>>(),
        "suggested_by_name": suggestions,
        "account_list": { "count": catalog.designs.len(), "synced_at": catalog.synced_at },
    })
}

fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value).map_err(|err| err.to_string())
}

pub(crate) fn list(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let (_, catalog) = catalog()?;
    let mut linked = load_project(&project).map_err(|err| format!("{err:#}"))?;
    linked.refresh_from(&catalog);
    pretty(&report(&project, &linked, &catalog))
}

pub(crate) fn sync(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let (path, mut catalog) = catalog()?;
    let (designs, rejected) = parse_artifacts(arguments, &Catalog::default())?;
    if designs.is_empty() {
        return Err(
            "nenhum artefato com link https://claude.ai/… válido; a lista não mudou".to_owned(),
        );
    }
    let append = arguments
        .get("append")
        .and_then(Value::as_bool)
        .unwrap_or_default();
    catalog.sync(designs, append, Utc::now());
    save_catalog(&path, &catalog).map_err(|err| format!("{err:#}"))?;
    let linked = load_project(&project).map_err(|err| format!("{err:#}"))?;
    let mut result = report(&project, &linked, &catalog);
    result["rejected"] = json!(rejected);
    pretty(&result)
}

pub(crate) fn link(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let (_, catalog) = catalog()?;
    let (designs, rejected) = parse_artifacts(arguments, &catalog)?;
    let main = string_arg(arguments, "main")
        .map(|url| normalize_url(url).ok_or_else(|| format!("link inválido em main: {url}")))
        .transpose()?;
    let linked = update_project(&project, |linked| {
        for design in designs {
            linked.link(design);
        }
        let main_applied = main.as_deref().is_none_or(|url| linked.set_main(url));
        (linked.clone(), main_applied)
    })
    .map_err(|err| format!("{err:#}"))?;
    let (linked, main_applied) = linked;
    let mut result = report(&project, &linked, &catalog);
    result["rejected"] = json!(rejected);
    if !main_applied {
        result["warning"] =
            json!("main não mudou: o link precisa ser um design system vinculado a este projeto");
    }
    pretty(&result)
}

pub(crate) fn unlink(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let urls: Vec<String> = arguments
        .get("urls")
        .and_then(Value::as_array)
        .ok_or("parâmetro obrigatório ausente: urls")?
        .iter()
        .filter_map(Value::as_str)
        .filter_map(normalize_url)
        .collect();
    let (_, catalog) = catalog()?;
    let (linked, removed) = update_project(&project, |linked| {
        let removed = urls.iter().filter(|url| linked.unlink(url)).count();
        (linked.clone(), removed)
    })
    .map_err(|err| format!("{err:#}"))?;
    let mut result = report(&project, &linked, &catalog);
    result["removed"] = json!(removed);
    pretty(&result)
}

#[cfg(test)]
#[path = "designs_tests.rs"]
mod tests;
