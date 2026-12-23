//! Blocking file access; run it off the UI thread.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Catalog, ProjectDesigns};

const KIKITO_DIR: &str = ".kikito";
const PROJECT_FILE: &str = "designs.json";
const CATALOG_FILE: &str = "artifacts-catalog.json";

pub fn project_file(project: &Path) -> PathBuf {
    project.join(KIKITO_DIR).join(PROJECT_FILE)
}

pub fn catalog_path() -> Result<PathBuf> {
    let home = dirs::home_dir().context("pasta do usuário não encontrada")?;
    Ok(home.join(KIKITO_DIR).join(CATALOG_FILE))
}

pub fn load_project(project: &Path) -> Result<ProjectDesigns> {
    read::<ProjectDesigns>(&project_file(project)).map(ProjectDesigns::sanitized)
}

pub fn save_project(project: &Path, designs: &ProjectDesigns) -> Result<()> {
    write(&project_file(project), designs)
}

/// Loads, changes and saves the links of `project`. An unreadable file is an error, never
/// overwritten.
pub fn update_project<T>(
    project: &Path,
    change: impl FnOnce(&mut ProjectDesigns) -> T,
) -> Result<T> {
    let mut designs = load_project(project)?;
    let result = change(&mut designs);
    save_project(project, &designs)?;
    Ok(result)
}

pub fn load_catalog(path: &Path) -> Result<Catalog> {
    read::<Catalog>(path).map(Catalog::sanitized)
}

pub fn save_catalog(path: &Path, catalog: &Catalog) -> Result<()> {
    write(path, catalog)
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("{} não é um JSON válido", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(error) => {
            Err(error).with_context(|| format!("não foi possível ler {}", path.display()))
        }
    }
}

/// Writes through a sibling file so a reader never sees half a document.
fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let describe = || format!("não foi possível salvar {}", path.display());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(describe)?;
    }
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temporary, text).with_context(describe)?;
    fs::rename(&temporary, path)
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
        .with_context(describe)
}
