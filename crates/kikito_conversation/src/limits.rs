use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const STATUS_LINE: &str = "statusLine";

/// Share of a plan limit already used.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Window {
    pub used_percentage: f64,
    /// Unix time, in seconds.
    pub resets_at: Option<i64>,
}

/// What Claude Code reports to its status line.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Limits {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    pub context_percentage: Option<f64>,
    pub model: Option<String>,
}

/// `~/.kikito/claude`.
pub fn limits_folder() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".kikito").join("claude"))
}

/// Stores the status line input of Claude Code and returns the line to show in its terminal.
pub fn record_limits(folder: &Path, input: &str) -> Result<String> {
    let input: Value = serde_json::from_str(input).context("entrada inválida")?;
    let window = |name: &str| {
        let window = &input["rate_limits"][name];
        window["used_percentage"]
            .as_f64()
            .map(|used_percentage| Window {
                used_percentage,
                resets_at: window["resets_at"].as_i64(),
            })
    };
    let limits = Limits {
        five_hour: window("five_hour"),
        seven_day: window("seven_day"),
        context_percentage: input["context_window"]["used_percentage"].as_f64(),
        model: input["model"]["display_name"].as_str().map(str::to_owned),
    };
    let path = file(folder, input["session_id"].as_str().unwrap_or_default())
        .context("sessão sem identificador")?;
    fs::create_dir_all(folder)?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec(&limits)?)?;
    fs::rename(&temporary, &path)?;
    Ok(line(&limits))
}

pub fn read_limits(folder: &Path, session_id: &str) -> Option<Limits> {
    let bytes = fs::read(file(folder, session_id)?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn file(folder: &Path, session_id: &str) -> Option<PathBuf> {
    let plain = session_id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-');
    (plain && !session_id.is_empty()).then(|| folder.join(format!("{session_id}.json")))
}

fn line(limits: &Limits) -> String {
    let part = |name: &str, used: Option<f64>| used.map(|used| format!("{name} {used:.0}%"));
    [
        limits.model.clone(),
        part("5h", limits.five_hour.map(|window| window.used_percentage)),
        part(
            "semana",
            limits.seven_day.map(|window| window.used_percentage),
        ),
        part("contexto", limits.context_percentage),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

pub fn limits_enabled(claude: &Path) -> bool {
    settings(claude).is_ok_and(|settings| is_ours(&settings))
}

/// Points the status line of Claude Code at `program`, keeping every other setting. Refuses to
/// replace a status line that the person configured.
pub fn enable_limits(claude: &Path, program: &Path) -> Result<()> {
    let mut settings = settings(claude)?;
    if settings.contains_key(STATUS_LINE) && !is_ours(&settings) {
        bail!("o Claude Code já usa outra linha de status");
    }
    // Claude Code runs this line in Git Bash on Windows, where a backslash escapes.
    let program = program.to_string_lossy().replace('\\', "/");
    settings.insert(
        STATUS_LINE.to_owned(),
        json!({"type": "command", "command": format!("\"{program}\" claude-status")}),
    );
    save(claude, &settings)
}

pub fn disable_limits(claude: &Path) -> Result<()> {
    let mut settings = settings(claude)?;
    if is_ours(&settings) {
        settings.remove(STATUS_LINE);
        save(claude, &settings)?;
    }
    Ok(())
}

fn is_ours(settings: &Map<String, Value>) -> bool {
    settings
        .get(STATUS_LINE)
        .and_then(|line| line["command"].as_str())
        .is_some_and(|command| {
            command.contains("kikito-browser") && command.ends_with("claude-status")
        })
}

fn settings(claude: &Path) -> Result<Map<String, Value>> {
    match fs::read_to_string(claude.join("settings.json")) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .context("não consegui ler as configurações do Claude Code"),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error).context("não consegui ler as configurações do Claude Code"),
    }
}

fn save(claude: &Path, settings: &Map<String, Value>) -> Result<()> {
    fs::create_dir_all(claude)?;
    let path = claude.join("settings.json");
    let temporary = claude.join(format!("settings.json.kikito-{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_string_pretty(settings)? + "\n")?;
    fs::rename(&temporary, &path).context("não consegui salvar as configurações do Claude Code")
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
