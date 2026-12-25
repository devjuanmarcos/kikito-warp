//! Finds the tests, checks, builds and other scripts a project declares. It only reads files:
//! nothing of the project runs here.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde_json::Value as Json;
use serde_yaml::Value as Yaml;
use sha2::{Digest, Sha256};
use toml::Value as Toml;

use crate::detect::{MAX_DEPTH, folders, is_plain_word, package_manager, relative_folder};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_INCLUDED_FILES: usize = 40;
/// Scripts npm runs by itself, not meant for a person.
const NODE_LIFECYCLE: &[&str] = &[
    "preinstall",
    "install",
    "postinstall",
    "prepare",
    "preprepare",
    "postprepare",
    "prepublish",
    "prepublishOnly",
    "prepack",
    "postpack",
    "dependencies",
];

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TaskKind {
    Test,
    Lint,
    Build,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum TaskTool {
    Node,
    Cargo,
    Make,
    Just,
    Taskfile,
    Composer,
    Python,
}

impl TaskTool {
    const ALL: [Self; 7] = [
        Self::Node,
        Self::Cargo,
        Self::Make,
        Self::Just,
        Self::Taskfile,
        Self::Composer,
        Self::Python,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Node => "Node",
            Self::Cargo => "Cargo",
            Self::Make => "Make",
            Self::Just => "just",
            Self::Taskfile => "Task",
            Self::Composer => "Composer",
            Self::Python => "Python",
        }
    }

    /// In the order the tool itself looks for them.
    fn file_names(self) -> &'static [&'static str] {
        match self {
            Self::Node => &["package.json"],
            Self::Cargo => &["Cargo.toml"],
            Self::Make => &["GNUmakefile", "makefile", "Makefile"],
            Self::Just => &["justfile", "Justfile", ".justfile"],
            Self::Taskfile => &[
                "Taskfile.yml",
                "taskfile.yml",
                "Taskfile.yaml",
                "taskfile.yaml",
                "Taskfile.dist.yml",
                "taskfile.dist.yml",
                "Taskfile.dist.yaml",
                "taskfile.dist.yaml",
            ],
            Self::Composer => &["composer.json"],
            Self::Python => &["pyproject.toml"],
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Task {
    pub name: String,
    pub kind: TaskKind,
    /// What is typed in the terminal.
    pub command: String,
    /// What the project's file says the task does.
    pub definition: String,
}

impl Task {
    fn new(name: &str, command: String, definition: String) -> Self {
        Self {
            name: name.to_owned(),
            kind: kind_of(name),
            command,
            definition,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskFile {
    pub tool: TaskTool,
    /// Relative to the project, with `/`.
    pub path: String,
    pub folder: PathBuf,
    pub tasks: Vec<Task>,
    /// Changes when anything the file runs changes.
    pub fingerprint: String,
    pub problem: Option<String>,
}

/// What a file declares, and the text that decides what its tasks run.
#[derive(Default)]
struct Declared {
    tasks: Vec<Task>,
    source: String,
}

pub fn find_tasks(project: &Path) -> Vec<TaskFile> {
    let mut files = Vec::new();
    let mut cargo_workspaces: Vec<PathBuf> = Vec::new();
    for folder in folders(project) {
        for tool in TaskTool::ALL {
            if tool == TaskTool::Cargo {
                let is_member = cargo_workspaces.iter().any(|root| folder.starts_with(root));
                if is_member {
                    continue;
                }
                if is_cargo_workspace(&folder) {
                    cargo_workspaces.push(folder.clone());
                }
            }
            files.extend(read_tasks(project, &folder, tool));
        }
    }
    files
}

/// `file` as it is on the disk now. Nothing when it no longer has tasks.
pub fn reread_tasks(project: &Path, file: &TaskFile) -> Option<TaskFile> {
    read_tasks(project, &file.folder, file.tool)
}

fn read_tasks(project: &Path, folder: &Path, tool: TaskTool) -> Option<TaskFile> {
    let name = file_in(folder, tool.file_names())?;
    let path = folder.join(&name);
    let relative = relative_folder(project, folder);
    let declared = read_text(&path).and_then(|text| match tool {
        TaskTool::Node => node_tasks(folder, &text),
        TaskTool::Cargo => cargo_tasks(&text),
        TaskTool::Make => Ok(make_tasks(folder, &path, &text)),
        TaskTool::Just => Ok(just_tasks(folder, &path, &text)),
        TaskTool::Taskfile => taskfile_tasks(folder, &path, &text),
        TaskTool::Composer => composer_tasks(&text),
        TaskTool::Python => python_tasks(folder, &text),
    });
    let (declared, problem) = match declared {
        Ok(declared) if declared.tasks.is_empty() => return None,
        Ok(declared) => (declared, None),
        Err(error) => (Declared::default(), Some(format!("{error:#}"))),
    };
    Some(TaskFile {
        tool,
        path: if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        },
        folder: folder.to_path_buf(),
        fingerprint: fingerprint(&declared),
        tasks: declared.tasks,
        problem,
    })
}

/// The first of `names` that exists, compared with exact case even where the system ignores it.
fn file_in(folder: &Path, names: &[&str]) -> Option<String> {
    let existing: HashSet<String> = fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names
        .iter()
        .find(|name| existing.contains(**name) && folder.join(name).is_file())
        .map(|name| (*name).to_owned())
}

fn read_text(path: &Path) -> Result<String> {
    let size = fs::metadata(path).context("não foi possível ler")?.len();
    ensure!(size <= MAX_FILE_BYTES, "arquivo grande demais");
    let text = fs::read_to_string(path).context("não foi possível ler")?;
    Ok(text.trim_start_matches('\u{feff}').to_owned())
}

fn fingerprint(declared: &Declared) -> String {
    let mut hash = Sha256::new();
    for task in &declared.tasks {
        for part in [&task.name, &task.command, &task.definition] {
            hash.update(part.len().to_le_bytes());
            hash.update(part);
        }
    }
    hash.update(&declared.source);
    hex::encode(hash.finalize())
}

fn kind_of(name: &str) -> TaskKind {
    name.to_lowercase()
        .split([':', '-', '_', '.', ' '])
        .find_map(|word| match word {
            "test" | "tests" | "spec" | "specs" | "e2e" | "pytest" | "phpunit" | "jest"
            | "vitest" | "coverage" => Some(TaskKind::Test),
            "lint" | "eslint" | "clippy" | "format" | "fmt" | "prettier" | "typecheck"
            | "types" | "tsc" | "check" | "stan" | "phpstan" | "mypy" | "ruff" | "pint" => {
                Some(TaskKind::Lint)
            }
            "build" | "compile" | "bundle" | "dist" | "package" => Some(TaskKind::Build),
            _ => None,
        })
        .unwrap_or(TaskKind::Other)
}

fn node_tasks(folder: &Path, text: &str) -> Result<Declared> {
    let package: Json = serde_json::from_str(text).context("JSON inválido")?;
    let Some(scripts) = package.get("scripts").and_then(Json::as_object) else {
        return Ok(Declared::default());
    };
    let manager = package_manager(folder);
    let is_hook = |name: &str| {
        ["pre", "post"].iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|base| scripts.contains_key(base))
        })
    };
    let tasks = scripts
        .iter()
        .filter(|(name, _)| {
            is_plain_word(name) && !NODE_LIFECYCLE.contains(&name.as_str()) && !is_hook(name)
        })
        .filter_map(|(name, line)| {
            Some(Task::new(
                name,
                manager.run(name, ""),
                line.as_str()?.to_owned(),
            ))
        })
        .collect();
    Ok(Declared {
        tasks,
        source: serde_json::to_string(scripts)?,
    })
}

fn composer_tasks(text: &str) -> Result<Declared> {
    let package: Json = serde_json::from_str(text).context("JSON inválido")?;
    let Some(scripts) = package.get("scripts").and_then(Json::as_object) else {
        return Ok(Declared::default());
    };
    let tasks = scripts
        .iter()
        .filter(|(name, _)| {
            is_plain_word(name) && !name.starts_with("pre-") && !name.starts_with("post-")
        })
        .map(|(name, lines)| {
            let definition = match lines {
                Json::String(line) => line.clone(),
                Json::Array(lines) => lines
                    .iter()
                    .filter_map(Json::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                other => other.to_string(),
            };
            // Composer stops scripts after five minutes unless told otherwise.
            Task::new(
                name,
                format!("composer run-script --timeout=0 {name}"),
                definition,
            )
        })
        .collect();
    Ok(Declared {
        tasks,
        source: serde_json::to_string(scripts)?,
    })
}

fn is_cargo_workspace(folder: &Path) -> bool {
    read_text(&folder.join("Cargo.toml"))
        .ok()
        .and_then(|text| toml::from_str::<Toml>(&text).ok())
        .is_some_and(|manifest| manifest.get("workspace").is_some())
}

fn cargo_tasks(text: &str) -> Result<Declared> {
    let manifest = parse_toml(text)?;
    if manifest.get("package").is_none() && manifest.get("workspace").is_none() {
        return Ok(Declared::default());
    }
    let tasks = [
        ("test", "cargo test"),
        ("clippy", "cargo clippy --all-targets"),
        ("fmt", "cargo fmt --check"),
        ("build", "cargo build"),
    ]
    .into_iter()
    .map(|(name, command)| Task::new(name, command.to_owned(), command.to_owned()))
    .collect();
    Ok(Declared {
        tasks,
        source: String::new(),
    })
}

fn parse_toml(text: &str) -> Result<Toml> {
    toml::from_str(text)
        .map_err(|error| anyhow::anyhow!("TOML inválido: {}", error.message().trim()))
}

fn python_tasks(folder: &Path, text: &str) -> Result<Declared> {
    let project = parse_toml(text)?;
    let section = |path: &[&str]| {
        path.iter()
            .try_fold(&project, |value, key| value.get(key))
            .cloned()
    };
    let runner = folder.ancestors().take(MAX_DEPTH + 1).find_map(|folder| {
        [
            ("uv.lock", "uv"),
            ("poetry.lock", "poetry"),
            ("pdm.lock", "pdm"),
        ]
        .into_iter()
        .find(|(lock, _)| folder.join(lock).is_file())
        .map(|(_, program)| program)
    });
    let through_runner = |command: &str| match runner {
        Some(program) => format!("{program} run {command}"),
        None => command.to_owned(),
    };
    let mut tasks = Vec::new();
    let mut source = String::new();
    for (path, prefix) in [
        (&["tool", "poe", "tasks"][..], through_runner("poe")),
        (
            &["tool", "taskipy", "tasks"][..],
            through_runner("python -m taskipy"),
        ),
        (&["tool", "pdm", "scripts"][..], "pdm run".to_owned()),
        (
            &["tool", "hatch", "envs", "default", "scripts"][..],
            "hatch run".to_owned(),
        ),
    ] {
        let Some(Toml::Table(scripts)) = section(path) else {
            continue;
        };
        for (name, value) in &scripts {
            if is_plain_word(name) && !name.starts_with('_') {
                tasks.push(Task::new(
                    name,
                    format!("{prefix} {name}"),
                    toml_definition(value),
                ));
            }
        }
        source.push_str(&Toml::Table(scripts).to_string());
    }
    for (path, name, command) in [
        (&["tool", "pytest"][..], "pytest", "pytest"),
        (&["tool", "ruff"][..], "ruff check", "ruff check"),
        (&["tool", "mypy"][..], "mypy", "mypy ."),
    ] {
        if section(path).is_some() {
            let command = through_runner(command);
            tasks.push(Task::new(name, command.clone(), command));
        }
    }
    if section(&["build-system"]).is_some() {
        let command = match runner {
            Some(program) => format!("{program} build"),
            None => "python -m build".to_owned(),
        };
        tasks.push(Task::new("build", command.clone(), command));
    }
    let mut seen = HashSet::new();
    tasks.retain(|task| seen.insert(task.command.clone()));
    Ok(Declared { tasks, source })
}

fn toml_definition(value: &Toml) -> String {
    match value {
        Toml::String(line) => line.clone(),
        Toml::Array(lines) => lines
            .iter()
            .map(toml_definition)
            .collect::<Vec<_>>()
            .join("\n"),
        Toml::Table(table) => ["cmd", "shell", "script", "call", "sequence", "composite"]
            .iter()
            .find_map(|key| table.get(*key))
            .map(toml_definition)
            .unwrap_or_else(|| value.to_string()),
        Toml::Integer(_) | Toml::Float(_) | Toml::Boolean(_) | Toml::Datetime(_) => {
            value.to_string()
        }
    }
}

fn make_tasks(folder: &Path, path: &Path, text: &str) -> Declared {
    let tasks = make_targets(text)
        .into_iter()
        .map(|(name, definition)| Task::new(&name, format!("make {name}"), definition))
        .collect();
    Declared {
        tasks,
        source: with_included(folder, path, text, make_includes),
    }
}

/// Targets a person can ask for, with their recipes.
fn make_targets(text: &str) -> Vec<(String, String)> {
    struct Target {
        name: String,
        needs: String,
        recipe: Vec<String>,
    }
    let mut targets: Vec<Target> = Vec::new();
    let mut phony: HashSet<String> = HashSet::new();
    let mut current: Vec<usize> = Vec::new();
    let mut in_define = false;
    let text = text.replace("\r\n", "\n").replace("\\\n", " ");
    for line in text.lines() {
        let trimmed = line.trim();
        if in_define {
            in_define = trimmed != "endef";
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(recipe) = line.strip_prefix('\t') {
            for index in &current {
                targets[*index].recipe.push(recipe.trim().to_owned());
            }
            continue;
        }
        if trimmed.starts_with("define ") || trimmed.starts_with("override define ") {
            in_define = true;
            continue;
        }
        if ["ifeq", "ifneq", "ifdef", "ifndef", "else", "endif"]
            .iter()
            .any(|word| trimmed.starts_with(word))
        {
            continue;
        }
        current.clear();
        let Some((names, rest)) = trimmed.split_once(':') else {
            continue;
        };
        let rest = rest.strip_prefix(':').unwrap_or(rest);
        if names.contains('=') || rest.starts_with('=') || rest.starts_with(":=") {
            continue;
        }
        let (needs, inline) = match rest.split_once(';') {
            Some((needs, inline)) => (needs, Some(inline.trim())),
            None => (rest, None),
        };
        let needs = needs.split(" #").next().unwrap_or_default().trim();
        if names.trim() == ".PHONY" {
            phony.extend(needs.split_whitespace().map(str::to_owned));
            continue;
        }
        if needs.contains('=') {
            // A variable that only exists for these targets.
            continue;
        }
        for name in names.split_whitespace() {
            if !is_plain_word(name) || name.starts_with('.') {
                continue;
            }
            let index = targets
                .iter()
                .position(|target| target.name == name)
                .unwrap_or_else(|| {
                    targets.push(Target {
                        name: name.to_owned(),
                        needs: String::new(),
                        recipe: Vec::new(),
                    });
                    targets.len() - 1
                });
            let target = &mut targets[index];
            if target.needs.is_empty() {
                target.needs = needs.to_owned();
            }
            target.recipe.extend(inline.map(str::to_owned));
            current.push(index);
        }
    }
    targets
        .into_iter()
        .filter(|target| phony.contains(&target.name) || !target.name.contains('.'))
        .map(|target| {
            let definition = if target.recipe.is_empty() {
                target.needs
            } else {
                target.recipe.join("\n")
            };
            (target.name, definition)
        })
        .collect()
}

fn make_includes(folder: &Path, text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            ["include ", "-include ", "sinclude "]
                .iter()
                .find_map(|word| line.strip_prefix(word))
        })
        .flat_map(str::split_whitespace)
        .map(|file| folder.join(file))
        .collect()
}

fn just_tasks(folder: &Path, path: &Path, text: &str) -> Declared {
    let tasks = just_recipes(text)
        .into_iter()
        .map(|(name, definition)| Task::new(&name, format!("just {name}"), definition))
        .collect();
    Declared {
        tasks,
        source: with_included(folder, path, text, just_includes),
    }
}

/// Recipes that run without arguments.
fn just_recipes(text: &str) -> Vec<(String, String)> {
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#""[^"]*"|'[^']*'"#).expect("valid pattern"));
    static RECIPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^@?([A-Za-z_][A-Za-z0-9_-]*)((?:\s[^:]*)?):(?:[^=]|$)").expect("valid pattern")
    });
    let mut recipes: Vec<(String, Vec<String>)> = Vec::new();
    let mut current: Option<usize> = None;
    let mut private = false;
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            if let Some(index) = current {
                recipes[index].1.push(line.trim().to_owned());
            }
            continue;
        }
        current = None;
        if line.starts_with('[') {
            private |= line.contains("private");
            continue;
        }
        let was_private = std::mem::take(&mut private);
        let unquoted = QUOTED.replace_all(line, "\"\"");
        let Some(parts) = RECIPE.captures(&unquoted) else {
            continue;
        };
        let name = &parts[1];
        let needs_arguments = parts[2]
            .split_whitespace()
            .any(|parameter| !parameter.contains('=') && !parameter.starts_with('*'));
        if was_private || name.starts_with('_') || needs_arguments {
            continue;
        }
        let index = recipes
            .iter()
            .position(|(known, _)| known == name)
            .unwrap_or_else(|| {
                recipes.push((name.to_owned(), Vec::new()));
                recipes.len() - 1
            });
        let needs = unquoted[parts.get(2).map_or(0, |part| part.end()) + 1..].trim();
        if !needs.is_empty() {
            recipes[index].1.push(needs.to_owned());
        }
        current = Some(index);
    }
    recipes
        .into_iter()
        .map(|(name, lines)| (name, lines.join("\n")))
        .collect()
}

fn just_includes(folder: &Path, text: &str) -> Vec<PathBuf> {
    let unquote = |path: &str| path.trim().trim_matches(['"', '\'']).to_owned();
    text.lines()
        .flat_map(|line| {
            if let Some(path) = line
                .strip_prefix("import? ")
                .or_else(|| line.strip_prefix("import "))
            {
                return vec![folder.join(unquote(path))];
            }
            let Some(module) = line
                .strip_prefix("mod? ")
                .or_else(|| line.strip_prefix("mod "))
            else {
                return Vec::new();
            };
            match module.trim().split_once(char::is_whitespace) {
                Some((_, path)) => vec![folder.join(unquote(path))],
                None => {
                    let name = module.trim();
                    ["mod.just", "justfile", "Justfile", ".justfile"]
                        .iter()
                        .map(|file| folder.join(name).join(file))
                        .chain([folder.join(format!("{name}.just"))])
                        .collect()
                }
            }
        })
        .collect()
}

fn taskfile_tasks(folder: &Path, path: &Path, text: &str) -> Result<Declared> {
    let document: Yaml = serde_yaml::from_str(text).context("YAML inválido")?;
    let Some(definitions) = document.get("tasks").and_then(Yaml::as_mapping) else {
        return Ok(Declared::default());
    };
    let tasks = definitions
        .iter()
        .filter_map(|(name, definition)| {
            let name = name.as_str().filter(|name| is_plain_word(name))?;
            let internal = definition.get("internal").and_then(Yaml::as_bool) == Some(true);
            // The tool would stop to ask for the values.
            let needs_values = definition.get("requires").is_some();
            (!internal && !needs_values)
                .then(|| Task::new(name, format!("task {name}"), taskfile_commands(definition)))
        })
        .collect();
    Ok(Declared {
        tasks,
        source: with_included(folder, path, text, taskfile_includes),
    })
}

fn taskfile_commands(definition: &Yaml) -> String {
    match definition {
        Yaml::String(line) => line.clone(),
        Yaml::Sequence(lines) => lines
            .iter()
            .map(taskfile_commands)
            .collect::<Vec<_>>()
            .join("\n"),
        Yaml::Mapping(_) => {
            if let Some(lines) = ["cmds", "cmd", "deps"]
                .iter()
                .find_map(|key| definition.get(*key))
            {
                taskfile_commands(lines)
            } else if let Some(name) = definition.get("task").and_then(Yaml::as_str) {
                format!("task {name}")
            } else {
                String::new()
            }
        }
        Yaml::Null | Yaml::Bool(_) | Yaml::Number(_) => String::new(),
    }
}

fn taskfile_includes(folder: &Path, text: &str) -> Vec<PathBuf> {
    let Ok(document) = serde_yaml::from_str::<Yaml>(text) else {
        return Vec::new();
    };
    let Some(includes) = document.get("includes").and_then(Yaml::as_mapping) else {
        return Vec::new();
    };
    includes
        .iter()
        .filter_map(|(_, include)| {
            include
                .as_str()
                .or_else(|| include.get("taskfile").and_then(Yaml::as_str))
        })
        .flat_map(|path| {
            let path = folder.join(path);
            TaskTool::Taskfile
                .file_names()
                .iter()
                .map(|name| path.join(name))
                .chain([path.clone()])
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `text` and the files it brings in, so a change in any of them asks for the user's trust again.
fn with_included(
    folder: &Path,
    path: &Path,
    text: &str,
    includes: fn(&Path, &str) -> Vec<PathBuf>,
) -> String {
    let mut source = text.to_owned();
    let mut seen = HashSet::from([canonical(path)]);
    let mut waiting = includes(folder, text);
    while let Some(path) = waiting.pop() {
        if seen.len() > MAX_INCLUDED_FILES {
            break;
        }
        if !path.is_file() || !seen.insert(canonical(&path)) {
            continue;
        }
        let Ok(text) = read_text(&path) else {
            continue;
        };
        source.push_str("\n\0");
        source.push_str(&text);
        waiting.extend(includes(path.parent().unwrap_or(folder), &text));
    }
    source
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tests;
