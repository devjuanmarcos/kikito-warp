//! Kikito Terminal self-update: compares the installed version with the latest GitHub release and
//! runs the installer in its background-update mode.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::tools::ToolResult;

const DEFAULT_REPO: &str = "devjuanmarcos/kikito-warp";
/// Overrides the GitHub repository (`owner/name`) releases are read from.
const REPO_ENV: &str = "KIKITO_UPDATE_REPO";
const USER_AGENT: &str = "KikitoTerminal-updater";
const INSTALLER_SUFFIX: &str = "Setup.exe";
/// Inno Setup `AppId` of the OSS channel plus the `_is1` suffix Inno adds to its uninstall key.
const UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\warp-terminal-oss_is1";
const VERSION_FILE: &str = r"resources\bundled\metadata\version.json";

pub(crate) fn check_schema() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

pub(crate) fn update_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "confirm": {
                "type": "boolean",
                "description": "Precisa ser true. A atualização fecha o Kikito (e qualquer agente \
                                rodando dentro dele) e o reabre ao terminar."
            },
            "installer": {
                "type": "string",
                "description": "Caminho de um KikitoTerminalSetup.exe local para instalar no lugar \
                                da última release do GitHub (por exemplo um build próprio)."
            }
        },
        "required": ["confirm"],
        "additionalProperties": false
    })
}

/// A published release and its installer asset.
pub(crate) struct Release {
    tag: String,
    name: String,
    notes: String,
    url: String,
    asset_name: String,
    asset_url: String,
    asset_size: u64,
    sha256: Option<String>,
}

pub(crate) fn check(_arguments: &Value) -> ToolResult {
    let installed = installed_version();
    let release = latest_release()?;
    let available = match &installed {
        Some(installed) => is_newer(&release.tag, installed),
        None => true,
    };
    let report = json!({
        "installed": installed,
        "install_dir": install_dir().map(|dir| dir.display().to_string()),
        "latest": release.tag,
        "release_name": release.name,
        "release_url": release.url,
        "installer": release.asset_name,
        "installer_bytes": release.asset_size,
        "update_available": available,
        "summary": summary(&release.tag, installed.as_deref()),
        "notes": release.notes,
    });
    serde_json::to_string_pretty(&report).map_err(|error| error.to_string())
}

pub(crate) fn update(arguments: &Value) -> ToolResult {
    if cfg!(not(windows)) {
        return Err(format!(
            "A atualização automática só existe no Windows. Baixe o arquivo novo em \
             https://github.com/{}/releases e substitua o atual.",
            repo()
        ));
    }
    if arguments.get("confirm").and_then(Value::as_bool) != Some(true) {
        return Err(
            "Passe confirm: true. A atualização fecha o Kikito e todos os terminais e \
                    agentes abertos nele; confirme com o usuário antes."
                .to_owned(),
        );
    }
    let (installer, version) = match arguments.get("installer").and_then(Value::as_str) {
        Some(path) => {
            let path = PathBuf::from(path);
            if !path.is_file() {
                return Err(format!("Instalador não encontrado: {}", path.display()));
            }
            (path, "instalador local".to_owned())
        }
        None => {
            let release = latest_release()?;
            if let Some(installed) = installed_version()
                && !is_newer(&release.tag, &installed)
            {
                return Ok(format!(
                    "O Kikito já está na versão mais recente ({installed}; release {}).",
                    release.tag
                ));
            }
            let path = download(&release)?;
            (path, release.tag)
        }
    };
    let log = installer.with_extension("install.log");
    launch_installer(&installer, &log)?;
    Ok(format!(
        "Atualização iniciada ({version}). O instalador espera o Kikito fechar (ou o fecha em \
         ~15 s), instala e reabre o Kikito. Este servidor MCP também será fechado: depois \
         reconecte ou abra uma nova sessão. Log do instalador: {}",
        log.display()
    ))
}

fn repo() -> String {
    std::env::var(REPO_ENV)
        .ok()
        .filter(|repo| repo.split('/').count() == 2)
        .unwrap_or_else(|| DEFAULT_REPO.to_owned())
}

fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .build()
        .map_err(|error| format!("Falha ao criar o cliente HTTP: {error}"))
}

fn latest_release() -> Result<Release, String> {
    let repo = repo();
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let response = client(Duration::from_secs(30))?
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| format!("Não consegui consultar as releases de {repo}: {error}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(format!("{repo} ainda não tem nenhuma release publicada."));
    }
    if !response.status().is_success() {
        return Err(format!(
            "GitHub respondeu {} ao consultar a última release de {repo}.",
            response.status()
        ));
    }
    let body: Value = response
        .json()
        .map_err(|error| format!("Resposta inválida do GitHub: {error}"))?;
    parse_release(&body).ok_or_else(|| {
        format!("A última release de {repo} não tem um instalador *{INSTALLER_SUFFIX}.")
    })
}

pub(crate) fn parse_release(body: &Value) -> Option<Release> {
    let text = |value: &Value, key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let assets = body.get("assets")?.as_array()?;
    let installer = assets
        .iter()
        .find(|asset| text(asset, "name").is_some_and(|name| name.ends_with(INSTALLER_SUFFIX)))?;
    let asset_name = text(installer, "name")?;
    let checksum_name = format!("{asset_name}.sha256");
    let sha256 = text(installer, "digest")
        .and_then(|digest| digest.strip_prefix("sha256:").map(str::to_owned))
        .or_else(|| {
            assets
                .iter()
                .find(|asset| text(asset, "name").as_deref() == Some(checksum_name.as_str()))
                .and_then(|asset| text(asset, "browser_download_url"))
                .and_then(|url| fetch_checksum(&url))
        });
    Some(Release {
        tag: text(body, "tag_name")?,
        name: text(body, "name").unwrap_or_default(),
        notes: text(body, "body").unwrap_or_default(),
        url: text(body, "html_url").unwrap_or_default(),
        asset_url: text(installer, "browser_download_url")?,
        asset_size: installer.get("size").and_then(Value::as_u64).unwrap_or(0),
        asset_name,
        sha256,
    })
}

fn fetch_checksum(url: &str) -> Option<String> {
    let text = client(Duration::from_secs(30))
        .ok()?
        .get(url)
        .send()
        .ok()?
        .text()
        .ok()?;
    text.split_whitespace()
        .next()
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

fn download(release: &Release) -> Result<PathBuf, String> {
    let expected = release.sha256.as_deref().ok_or_else(|| {
        format!(
            "A release {} não publica o SHA-256 do instalador; recusei instalar sem conferir.",
            release.tag
        )
    })?;
    let dir = std::env::temp_dir()
        .join("KikitoUpdate")
        .join(sanitize(&release.tag));
    fs::create_dir_all(&dir)
        .map_err(|error| format!("Falha ao criar {}: {error}", dir.display()))?;
    let path = dir.join(sanitize(&release.asset_name));
    if path.is_file() && file_sha256(&path).is_ok_and(|hash| hash.eq_ignore_ascii_case(expected)) {
        return Ok(path);
    }
    let mut response = client(Duration::from_secs(30 * 60))?
        .get(&release.asset_url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|error| format!("Falha ao baixar {}: {error}", release.asset_name))?;
    let partial = path.with_extension("part");
    let mut file = File::create(&partial)
        .map_err(|error| format!("Falha ao criar {}: {error}", partial.display()))?;
    io::copy(&mut response, &mut file)
        .and_then(|_| file.flush())
        .map_err(|error| format!("Falha ao salvar o instalador: {error}"))?;
    drop(file);
    let actual = file_sha256(&partial)?;
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_file(&partial);
        return Err(format!(
            "SHA-256 do instalador não confere (esperado {expected}, obtido {actual}); \
             download descartado."
        ));
    }
    fs::rename(&partial, &path).map_err(|error| format!("Falha ao mover o instalador: {error}"))?;
    Ok(path)
}

pub(crate) fn file_sha256(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|error| format!("Falha ao abrir {}: {error}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| format!("Falha ao ler {}: {error}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|char| {
            if char.is_ascii_alphanumeric() || "._-".contains(char) {
                char
            } else {
                '_'
            }
        })
        .collect()
}

/// Starts the installer detached from this process and from Kikito's job object, so it survives
/// both closing. `/update=1` selects the installer's background-update path: wait for Kikito to
/// exit, then install and relaunch it.
fn launch_installer(installer: &Path, log: &Path) -> Result<(), String> {
    let mut command = Command::new(installer);
    command.args([
        "/update=1",
        "/NOCLOSEAPPLICATIONS",
        "/SILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
    ]);
    command.arg(format!("/LOG={}", log.display()));
    spawn_detached(command).map(|_| ()).map_err(|error| {
        format!(
            "Falha ao iniciar o instalador {}: {error}",
            installer.display()
        )
    })
}

/// Starts a program that goes on after this process and the job it is in end.
#[cfg(windows)]
pub(crate) fn spawn_detached(mut command: Command) -> io::Result<Child> {
    use std::os::windows::process::CommandExt;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const FLAGS: u32 = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    command.creation_flags(FLAGS | CREATE_BREAKAWAY_FROM_JOB);
    match command.spawn() {
        Ok(child) => Ok(child),
        // A job that forbids breakaway refuses the flag; the installer then shares our job.
        Err(error) if error.raw_os_error() == Some(5) => {
            command.creation_flags(FLAGS);
            command.spawn()
        }
        Err(error) => Err(error),
    }
}

#[cfg(not(windows))]
pub(crate) fn spawn_detached(_: Command) -> io::Result<Child> {
    Err(io::Error::other("isto só existe no Windows"))
}

/// The Kikito installation this server belongs to, or the one registered by the installer.
fn install_dir() -> Option<PathBuf> {
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf))
        .filter(|dir| dir.join(VERSION_FILE).is_file());
    beside_exe.or_else(registered_install_dir)
}

fn registered_install_dir() -> Option<PathBuf> {
    ["HKLM", "HKCU"].into_iter().find_map(|hive| {
        let output = Command::new("reg")
            .args([
                "query",
                &format!(r"{hive}\{UNINSTALL_KEY}"),
                "/v",
                "InstallLocation",
            ])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines()
            .find_map(|line| line.split_once("REG_SZ"))
            .map(|(_, value)| PathBuf::from(value.trim()))
            .filter(|dir| dir.join(VERSION_FILE).is_file())
    })
}

fn installed_version() -> Option<String> {
    let text = fs::read_to_string(install_dir()?.join(VERSION_FILE)).ok()?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    value.get("warp_version")?.as_str().map(str::to_owned)
}

/// Numeric components of a `v`-tag, ignoring a `git describe` suffix (`-<n>-g<sha>`).
pub(crate) fn version_numbers(tag: &str) -> Vec<u64> {
    let tag = tag.trim().trim_start_matches('v');
    let release = tag.split('-').next().unwrap_or(tag);
    release
        .split('.')
        .map_while(|part| {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .collect()
}

pub(crate) fn summary(latest: &str, installed: Option<&str>) -> String {
    match installed {
        None => format!("Não achei a versão instalada. A última publicada é {latest}."),
        Some(installed) if is_newer(latest, installed) => {
            format!("Há atualização: {latest} (instalada: {installed}).")
        }
        Some(installed) if is_newer(installed, latest) => format!(
            "A instalada ({installed}) é mais nova que a última publicada ({latest}). Nada a \
             atualizar."
        ),
        Some(installed) => format!("O Kikito já está na última versão publicada ({installed})."),
    }
}

/// Whether `latest` is a newer release than the `installed` version.
pub(crate) fn is_newer(latest: &str, installed: &str) -> bool {
    version_numbers(latest) > version_numbers(installed)
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
