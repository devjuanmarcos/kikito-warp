//! Asynchronous calls to the local `docker` CLI.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
use futures::{Stream, StreamExt as _};
#[cfg(not(target_family = "wasm"))]
use futures_lite::io::{AsyncBufRead, AsyncBufReadExt as _};
use serde_json::Value;
use warpui::r#async::FutureExt as _;

use super::{ContainerSummary, PS_FORMAT, parse_ps_output};

/// A hung engine leaves `docker` waiting forever, and the panel polls one query at a time.
const QUERY_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DockerError {
    /// No `docker` executable was found.
    NotInstalled,
    /// The command ran and exited with an error.
    Failed {
        stderr: String,
    },
    InvalidOutput,
}

impl DockerError {
    pub(crate) fn message(&self) -> String {
        match self {
            Self::NotInstalled => "Docker não encontrado neste computador".to_owned(),
            Self::Failed { stderr } => super::short_error(stderr),
            Self::InvalidOutput => "O Docker respondeu algo inesperado".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum DockerStatus {
    Checking,
    Running,
    /// The CLI exists but the engine does not answer.
    Stopped,
    NotInstalled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ContainerAction {
    Start,
    Stop,
    Restart,
    Remove,
}

impl ContainerAction {
    fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Start => &["start"],
            Self::Stop => &["stop"],
            Self::Restart => &["restart"],
            Self::Remove => &["rm", "-f"],
        }
    }

    pub(crate) fn progress_label(self) -> &'static str {
        match self {
            Self::Start => "iniciando…",
            Self::Stop => "parando…",
            Self::Restart => "reiniciando…",
            Self::Remove => "removendo…",
        }
    }
}

/// Docker Desktop's CLI, for when it is installed but not on the `PATH` the app inherited.
#[cfg(windows)]
const DOCKER_DESKTOP_CLI: &str = r"C:\Program Files\Docker\Docker\resources\bin\docker.exe";
#[cfg(windows)]
const DOCKER_DESKTOP_APP: &str = r"C:\Program Files\Docker\Docker\Docker Desktop.exe";

fn docker_program() -> PathBuf {
    #[cfg(windows)]
    {
        let bundled = Path::new(DOCKER_DESKTOP_CLI);
        if which_docker().is_none() && bundled.exists() {
            return bundled.to_path_buf();
        }
    }
    PathBuf::from("docker")
}

#[cfg(windows)]
fn which_docker() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join("docker.exe"))
        .find(|candidate| candidate.is_file())
}

/// Set once known: some installs only have `docker-compose`, without the `docker compose` plugin.
static HAS_ONLY_STANDALONE_COMPOSE: OnceLock<bool> = OnceLock::new();

/// Finds out which form of compose this computer has, for [`compose_command`].
#[cfg(not(target_family = "wasm"))]
pub(crate) async fn detect_compose() {
    if HAS_ONLY_STANDALONE_COMPOSE.get().is_some() {
        return;
    }
    let version = |program: PathBuf, arguments: &'static [&'static str]| async move {
        run_program(program, arguments, None, &Default::default())
            .await
            .is_ok()
    };
    let only_standalone = !version(docker_program(), &["compose", "version"]).await
        && version(PathBuf::from("docker-compose"), &["version"]).await;
    let _ = HAS_ONLY_STANDALONE_COMPOSE.set(only_standalone);
}

#[cfg(target_family = "wasm")]
pub(crate) async fn detect_compose() {}

/// `command` in the form of compose that works on this computer.
pub(crate) fn compose_command(command: &str) -> String {
    if HAS_ONLY_STANDALONE_COMPOSE.get() == Some(&true) {
        standalone_form(command)
    } else {
        command.to_owned()
    }
}

fn standalone_form(command: &str) -> String {
    let mut words = command.split_whitespace();
    if words.next() != Some("docker") || words.next() != Some("compose") {
        return command.to_owned();
    }
    let rest = command.split_once("compose").map_or("", |(_, rest)| rest);
    format!("docker-compose{rest}")
}

#[cfg(not(target_family = "wasm"))]
async fn run(arguments: &[&str], current_dir: Option<&Path>) -> Result<String, DockerError> {
    run_in(arguments, current_dir, &std::collections::BTreeMap::new()).await
}

#[cfg(not(target_family = "wasm"))]
async fn run_in(
    arguments: &[&str],
    current_dir: Option<&Path>,
    variables: &std::collections::BTreeMap<String, String>,
) -> Result<String, DockerError> {
    if let ["compose", compose_arguments @ ..] = arguments {
        detect_compose().await;
        if HAS_ONLY_STANDALONE_COMPOSE.get() == Some(&true) {
            let program = PathBuf::from("docker-compose");
            return run_program(program, compose_arguments, current_dir, variables).await;
        }
    }
    run_program(docker_program(), arguments, current_dir, variables).await
}

#[cfg(not(target_family = "wasm"))]
async fn run_program(
    program: PathBuf,
    arguments: &[&str],
    current_dir: Option<&Path>,
    variables: &std::collections::BTreeMap<String, String>,
) -> Result<String, DockerError> {
    use command::Stdio;
    use command::r#async::Command;

    let mut command = Command::new(program);
    command
        .args(arguments)
        .envs(variables)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(current_dir) = current_dir {
        command.current_dir(current_dir);
    }
    let output = command.output().await.map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => DockerError::NotInstalled,
        _ => DockerError::Failed {
            stderr: error.to_string(),
        },
    })?;
    if !output.status.success() {
        return Err(DockerError::Failed {
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    String::from_utf8(output.stdout).map_err(|_| DockerError::InvalidOutput)
}

#[cfg(target_family = "wasm")]
async fn run(_arguments: &[&str], _current_dir: Option<&Path>) -> Result<String, DockerError> {
    Err(DockerError::NotInstalled)
}

/// Runs a command that only reads state, killing it when the engine does not answer.
async fn query(arguments: &[&str]) -> Result<String, DockerError> {
    run(arguments, None)
        .with_timeout(QUERY_TIMEOUT)
        .await
        .unwrap_or_else(|_| {
            Err(DockerError::Failed {
                stderr: "o Docker não respondeu a tempo".to_owned(),
            })
        })
}

/// Runs `docker` in `folder` with extra variables, such as the ports a compose file reads.
#[cfg(not(target_family = "wasm"))]
pub(crate) async fn run_with_variables(
    arguments: Vec<String>,
    folder: PathBuf,
    variables: std::collections::BTreeMap<String, String>,
) -> Result<(), DockerError> {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    run_in(&arguments, Some(&folder), &variables)
        .await
        .map(|_| ())
}

#[cfg(target_family = "wasm")]
pub(crate) async fn run_with_variables(
    _arguments: Vec<String>,
    _folder: PathBuf,
    _variables: std::collections::BTreeMap<String, String>,
) -> Result<(), DockerError> {
    Err(DockerError::NotInstalled)
}

/// Whether the CLI exists and the engine answers.
pub(crate) async fn probe() -> DockerStatus {
    match query(&["version", "--format", "{{.Server.Version}}"]).await {
        Ok(_) => DockerStatus::Running,
        Err(DockerError::NotInstalled) => DockerStatus::NotInstalled,
        Err(DockerError::Failed { .. } | DockerError::InvalidOutput) => DockerStatus::Stopped,
    }
}

pub(crate) async fn list() -> Result<Vec<ContainerSummary>, DockerError> {
    let output = query(&["ps", "-a", "--no-trunc", "--format", PS_FORMAT]).await?;
    Ok(parse_ps_output(&output))
}

pub(crate) async fn apply(action: ContainerAction, ids: Vec<String>) -> Result<(), DockerError> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut arguments: Vec<&str> = action.arguments().to_vec();
    arguments.extend(ids.iter().map(String::as_str));
    run(&arguments, None).await.map(|_| ())
}

/// Starts the services of the compose file in `folder`, detached.
pub(crate) async fn compose_up(folder: PathBuf) -> Result<(), DockerError> {
    run(&["compose", "up", "-d"], Some(&folder))
        .await
        .map(|_| ())
}

pub(crate) async fn inspect(id: String) -> Result<ContainerDetails, DockerError> {
    let output = query(&["inspect", "--type", "container", &id]).await?;
    parse_inspect(&output).ok_or(DockerError::InvalidOutput)
}

pub(crate) async fn stats(id: String) -> Result<ContainerStats, DockerError> {
    let output = query(&[
        "stats",
        "--no-stream",
        "--format",
        "{{.CPUPerc}}\t{{.MemUsage}}\t{{.MemPerc}}\t{{.NetIO}}\t{{.BlockIO}}\t{{.PIDs}}",
        &id,
    ])
    .await?;
    parse_stats(&output).ok_or(DockerError::InvalidOutput)
}

/// Lines of `reader`. Containers may log bytes that are not UTF-8, which `lines()` fails on.
#[cfg(not(target_family = "wasm"))]
fn log_lines(reader: impl AsyncBufRead + Unpin) -> impl Stream<Item = std::io::Result<String>> {
    reader
        .split(b'\n')
        .map(|line| line.map(|line| String::from_utf8_lossy(&line).into_owned()))
}

/// Follows a container's logs, sending each stdout or stderr line until the container stops,
/// the receiver is dropped or the future is aborted (which kills the `docker logs` process).
#[cfg(not(target_family = "wasm"))]
pub(crate) async fn follow_logs(
    id: String,
    tail: usize,
    sender: async_channel::Sender<String>,
) -> Result<(), DockerError> {
    use command::Stdio;
    use command::r#async::Command;
    use futures_lite::io::BufReader;

    let tail = tail.to_string();
    let mut child = Command::new(docker_program())
        .args(["logs", "--follow", "--timestamps", "--tail", &tail, &id])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => DockerError::NotInstalled,
            _ => DockerError::Failed {
                stderr: error.to_string(),
            },
        })?;
    let stdout = child.stdout.take().ok_or(DockerError::InvalidOutput)?;
    let stderr = child.stderr.take().ok_or(DockerError::InvalidOutput)?;
    let mut lines = futures::stream::select(
        log_lines(BufReader::new(stdout)),
        log_lines(BufReader::new(stderr)),
    );
    while let Some(line) = lines.next().await {
        let Ok(line) = line else {
            break;
        };
        if sender.send(line).await.is_err() {
            break;
        }
    }
    drop(lines);
    // Left alone, `docker logs` only notices the closed pipes when the container logs again.
    let _ = child.kill();
    let _ = child.status().await;
    Ok(())
}

#[cfg(target_family = "wasm")]
pub(crate) async fn follow_logs(
    _id: String,
    _tail: usize,
    _sender: async_channel::Sender<String>,
) -> Result<(), DockerError> {
    Err(DockerError::NotInstalled)
}

/// Opens Docker Desktop so the engine starts; the panel's polling notices when it answers.
pub(crate) fn launch_docker_desktop() -> Result<(), DockerError> {
    #[cfg(windows)]
    {
        command::blocking::Command::new(DOCKER_DESKTOP_APP)
            .spawn()
            .map(|_| ())
            .map_err(|_| DockerError::NotInstalled)
    }
    #[cfg(target_os = "macos")]
    {
        command::blocking::Command::new("open")
            .args(["-a", "Docker"])
            .spawn()
            .map(|_| ())
            .map_err(|_| DockerError::NotInstalled)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err(DockerError::NotInstalled)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ContainerDetails {
    pub id: String,
    pub image: String,
    pub started_at: Option<String>,
    pub restart_count: u64,
    pub exit_code: Option<i64>,
    /// Docker's own last error, e.g. a port that could not be bound.
    pub error: Option<String>,
    pub env: Vec<(String, String)>,
    pub ports: Vec<super::PublishedPort>,
    pub mounts: Vec<Mount>,
    pub health: Option<HealthReport>,
    pub compose_depends_on: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Mount {
    /// "volume", "bind" or "tmpfs".
    pub kind: String,
    /// Volume name or host path.
    pub source: String,
    pub destination: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HealthReport {
    pub status: String,
    pub test: Option<String>,
    pub checks: Vec<HealthCheck>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HealthCheck {
    pub at: String,
    pub exit_code: i64,
    pub output: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ContainerStats {
    pub cpu: String,
    pub memory: String,
    pub memory_percent: String,
    pub network: String,
    pub block: String,
    pub pids: String,
}

fn text(value: &Value, path: &[&str]) -> Option<String> {
    let mut current = value;
    for key in path {
        current = current.get(key)?;
    }
    current
        .as_str()
        .map(str::to_owned)
        .filter(|text| !text.is_empty())
}

/// Reads the first container of `docker inspect` JSON output.
pub(crate) fn parse_inspect(json: &str) -> Option<ContainerDetails> {
    let root: Value = serde_json::from_str(json).ok()?;
    let container = root.as_array()?.first()?;
    let env = container
        .pointer("/Config/Env")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(Value::as_str)
                .map(|entry| match entry.split_once('=') {
                    Some((key, value)) => (key.to_owned(), value.to_owned()),
                    None => (entry.to_owned(), String::new()),
                })
                .collect()
        })
        .unwrap_or_default();
    let mut ports = Vec::new();
    if let Some(bindings) = container
        .pointer("/NetworkSettings/Ports")
        .and_then(Value::as_object)
    {
        for (container_port, hosts) in bindings {
            let (port, protocol) = container_port
                .split_once('/')
                .unwrap_or((container_port.as_str(), "tcp"));
            for host in hosts.as_array().into_iter().flatten() {
                let published = super::PublishedPort {
                    host_ip: text(host, &["HostIp"]).unwrap_or_default(),
                    host_port: text(host, &["HostPort"]).unwrap_or_default(),
                    container_port: port.to_owned(),
                    protocol: protocol.to_owned(),
                };
                let duplicate = ports.iter().any(|known: &super::PublishedPort| {
                    known.host_port == published.host_port
                        && known.container_port == published.container_port
                });
                if !duplicate && !published.host_port.is_empty() {
                    ports.push(published);
                }
            }
        }
    }
    let mounts = container
        .get("Mounts")
        .and_then(Value::as_array)
        .map(|mounts| {
            mounts
                .iter()
                .map(|mount| Mount {
                    kind: text(mount, &["Type"]).unwrap_or_default(),
                    source: text(mount, &["Name"])
                        .or_else(|| text(mount, &["Source"]))
                        .unwrap_or_default(),
                    destination: text(mount, &["Destination"]).unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    let health = container
        .pointer("/State/Health")
        .map(|health| HealthReport {
            status: text(health, &["Status"]).unwrap_or_default(),
            test: container
                .pointer("/Config/Healthcheck/Test")
                .and_then(Value::as_array)
                .map(|test| {
                    test.iter()
                        .filter_map(Value::as_str)
                        .filter(|part| !matches!(*part, "CMD" | "CMD-SHELL" | "NONE"))
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|test| !test.is_empty()),
            checks: health
                .get("Log")
                .and_then(Value::as_array)
                .map(|log| {
                    log.iter()
                        .rev()
                        .map(|check| HealthCheck {
                            at: text(check, &["Start"]).unwrap_or_default(),
                            exit_code: check.get("ExitCode").and_then(Value::as_i64).unwrap_or(-1),
                            output: text(check, &["Output"])
                                .unwrap_or_default()
                                .trim()
                                .to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        });
    let compose_depends_on = text(
        container,
        &["Config", "Labels", "com.docker.compose.depends_on"],
    )
    .map(|depends| {
        depends
            .split(',')
            .filter_map(|entry| entry.split(':').next())
            .map(str::trim)
            .filter(|service| !service.is_empty())
            .map(str::to_owned)
            .collect()
    })
    .unwrap_or_default();
    Some(ContainerDetails {
        id: text(container, &["Id"]).unwrap_or_default(),
        image: text(container, &["Config", "Image"]).unwrap_or_default(),
        started_at: text(container, &["State", "StartedAt"])
            .filter(|started| !started.starts_with("0001-")),
        restart_count: container
            .get("RestartCount")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        exit_code: container.pointer("/State/ExitCode").and_then(Value::as_i64),
        error: text(container, &["State", "Error"]),
        env,
        ports,
        mounts,
        health,
        compose_depends_on,
    })
}

pub(crate) fn parse_stats(output: &str) -> Option<ContainerStats> {
    let line = output.lines().find(|line| !line.trim().is_empty())?;
    let columns: Vec<&str> = line.split('\t').map(str::trim).collect();
    if columns.len() < 6 {
        return None;
    }
    Some(ContainerStats {
        cpu: columns[0].to_owned(),
        memory: columns[1].to_owned(),
        memory_percent: columns[2].to_owned(),
        network: columns[3].to_owned(),
        block: columns[4].to_owned(),
        pids: columns[5].to_owned(),
    })
}

#[cfg(test)]
#[path = "docker_tests.rs"]
mod tests;
