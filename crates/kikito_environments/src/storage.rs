use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use crate::{Environment, Project};

const KIKITO_DIR: &str = ".kikito";
const PROJECT_FILE: &str = "ambientes.yaml";
const TRUST_FILE: &str = "ambientes-confiados.json";
const FILE_NOTE: &str = "# Ambientes do Kikito Terminal. Não guarde senhas aqui: elas ficam no .env \
de cada pasta.\n";

/// Fingerprints of the environments the user agreed to run, by project folder and name.
pub(crate) type Trusted = BTreeMap<String, BTreeMap<String, String>>;

pub fn project_file(project: &Path) -> PathBuf {
    project.join(KIKITO_DIR).join(PROJECT_FILE)
}

/// The closest ancestor of `folder` that has environments.
pub fn project_with_environments(folder: &Path) -> Option<PathBuf> {
    folder
        .ancestors()
        .find(|folder| project_file(folder).is_file())
        .map(Path::to_path_buf)
}

pub fn load_project(project: &Path) -> Result<Project> {
    let path = project_file(project);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Project::default()),
        Err(error) => {
            return Err(error).with_context(|| format!("não foi possível ler {}", path.display()));
        }
    };
    let has_content = text
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    if !has_content {
        return Ok(Project::default());
    }
    serde_yaml::from_str(&text).with_context(|| format!("{} tem um erro", path.display()))
}

/// The environment as it looks in the project's file.
pub fn environment_yaml(environment: &Environment) -> String {
    let yaml = serde_yaml::to_string(environment).unwrap_or_default();
    yaml.trim_start_matches("---\n").to_owned()
}

pub fn save_project(project: &Path, contents: &Project) -> Result<()> {
    let yaml = serde_yaml::to_string(contents)?;
    let yaml = yaml.trim_start_matches("---\n");
    write(&project_file(project), &format!("{FILE_NOTE}{yaml}"))
}

/// Loads, changes and saves the environments of `project`. An unreadable file is an error, never
/// overwritten.
pub fn update_project<T>(
    project: &Path,
    change: impl FnOnce(&mut Project) -> Result<T>,
) -> Result<T> {
    let mut contents = load_project(project)?;
    let result = change(&mut contents)?;
    save_project(project, &contents)?;
    Ok(result)
}

/// Writes through a sibling file so a reader never sees half a document.
pub(crate) fn write(path: &Path, text: &str) -> Result<()> {
    let describe = || format!("não foi possível salvar {}", path.display());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(describe)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, text).with_context(describe)?;
    fs::rename(&temporary, path)
        .inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
        .with_context(describe)
}

/// A file of the Kikito folder in the user's home.
pub(crate) fn user_file(name: &str) -> Result<PathBuf> {
    let home = dirs::home_dir().context("pasta do usuário não encontrada")?;
    Ok(home.join(KIKITO_DIR).join(name))
}

fn trust_path() -> Result<PathBuf> {
    user_file(TRUST_FILE)
}

pub(crate) fn load_trusted(path: &Path) -> Result<Trusted> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("{} não é um JSON válido", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Trusted::default()),
        Err(error) => {
            Err(error).with_context(|| format!("não foi possível ler {}", path.display()))
        }
    }
}

/// Covers everything that decides what runs; names, ports and instructions may change freely.
fn fingerprint(environment: &Environment) -> String {
    let runs: Vec<_> = environment
        .services
        .iter()
        .map(|service| {
            (
                &service.name,
                service.kind,
                &service.folder,
                &service.command,
                &service.variables,
            )
        })
        .collect();
    let text = serde_json::to_string(&runs).unwrap_or_default();
    hex::encode(Sha256::digest(text))
}

pub(crate) fn project_key(project: &Path) -> String {
    fs::canonicalize(project)
        .unwrap_or_else(|_| project.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Whether the user already agreed to run these exact commands from this folder.
pub fn is_trusted(project: &Path, environment: &Environment) -> bool {
    trust_path()
        .and_then(|path| load_trusted(&path))
        .is_ok_and(|trusted| trusts(&trusted, &project_key(project), environment))
}

fn trusts(trusted: &Trusted, project: &str, environment: &Environment) -> bool {
    trusted
        .get(project)
        .and_then(|names| names.get(&environment.name))
        .is_some_and(|known| *known == fingerprint(environment))
}

pub fn trust(project: &Path, environment: &Environment) -> Result<()> {
    let path = trust_path()?;
    let mut trusted = load_trusted(&path)?;
    trusted
        .entry(project_key(project))
        .or_default()
        .insert(environment.name.clone(), fingerprint(environment));
    write(&path, &serde_json::to_string_pretty(&trusted)?)
}

/// The command that installs the packages of the Node project in `folder`, when they are missing.
pub fn missing_install(folder: &Path) -> Option<String> {
    let installed = folder
        .ancestors()
        .any(|folder| folder.join("node_modules").is_dir());
    if installed {
        return None;
    }
    install_command(folder)
}

/// The command that installs the packages of the Node project in `folder`.
pub fn install_command(folder: &Path) -> Option<String> {
    if !folder.join("package.json").is_file() {
        return None;
    }
    Some(format!(
        "{} install",
        crate::detect::package_manager(folder).program()
    ))
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
