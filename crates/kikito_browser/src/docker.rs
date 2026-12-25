//! Docker tools, backed by the `docker` CLI so they work whether or not Kikito is open.

use std::io::{self, Read};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::tools::{ToolResult, flag, required_string, string_arg, truncate_output};

const DEFAULT_LOG_LINES: u64 = 200;
/// The server answers one call at a time, so a command that never ends would block every tool.
const DEFAULT_TIMEOUT_SECS: u64 = 120;
const MAX_TIMEOUT_SECS: u64 = 3600;
/// Output kept per stream; older bytes are dropped.
const MAX_CAPTURED_BYTES: usize = 4 * 1024 * 1024;
const CONTROL_OPERATIONS: &[&str] = &["start", "stop", "restart", "pause", "unpause", "remove"];

fn container_property() -> Value {
    json!({ "type": "string", "description": "Nome ou id do container, como em docker_ps." })
}

pub(crate) fn ps_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "filter": {
                "type": "string",
                "description": "Só containers com este texto no nome, na imagem ou no projeto do \
                                Compose.",
            },
            "all": { "type": "boolean", "description": "Inclui os parados. Padrão: true." },
        },
    })
}

pub(crate) fn inspect_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": {
                "type": "string",
                "description": "Nome ou id de um container, imagem, volume ou rede.",
            },
            "path": {
                "type": "string",
                "description": "Parte a devolver, com pontos: State, NetworkSettings.Ports, \
                                Mounts.0. Padrão: tudo.",
            },
        },
        "required": ["container"],
    })
}

pub(crate) fn stats_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": {
                "type": "string",
                "description": "Nome ou id de um container. Padrão: todos em execução.",
            },
        },
    })
}

pub(crate) fn logs_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": container_property(),
            "tail": {
                "type": "integer",
                "minimum": 1,
                "description": "Linhas finais. Padrão: 200.",
            },
            "since": {
                "type": "string",
                "description": "Só a partir de: 10m, 2h ou 2026-12-05T10:00:00.",
            },
            "contains": {
                "type": "string",
                "description": "Só linhas com este texto, sem diferenciar maiúsculas. A busca \
                                percorre as últimas 5000 linhas.",
            },
        },
        "required": ["container"],
    })
}

pub(crate) fn control_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": container_property(),
            "operation": {
                "type": "string",
                "enum": CONTROL_OPERATIONS,
                "description": "remove apaga o container parado e o que foi gravado dentro dele; \
                                volumes ficam.",
            },
            "confirm": {
                "type": "boolean",
                "description": "Obrigatório como true em remove, depois que o usuário concordar.",
            },
        },
        "required": ["container", "operation"],
    })
}

pub(crate) fn exec_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": container_property(),
            "command": {
                "type": "array",
                "items": { "type": "string", "description": "Programa ou argumento." },
                "description": "Comando e argumentos, ex.: [\"psql\", \"-U\", \"postgres\", \
                                \"-c\", \"select 1\"]. Com pipe ou &&: [\"sh\", \"-c\", \"...\"].",
            },
            "workdir": {
                "type": "string",
                "description": "Pasta dentro do container. Padrão: a da imagem.",
            },
            "timeout_secs": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_TIMEOUT_SECS,
                "description": "Tempo máximo de espera em segundos. Padrão: 120.",
            },
        },
        "required": ["container", "command"],
    })
}

pub(crate) fn ps(arguments: &Value) -> ToolResult {
    let mut args = vec![
        "ps",
        "--no-trunc",
        "--format",
        "{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}\t{{.Label \"com.docker.compose.project\"}}",
    ];
    if arguments["all"].as_bool().unwrap_or(true) {
        args.push("--all");
    }
    let list = run_docker(&args)?;
    let filter = string_arg(arguments, "filter").unwrap_or_default();
    let rows = filter_rows(&list, filter);
    if rows.is_empty() {
        return Ok(if filter.is_empty() {
            "Nenhum container.".to_owned()
        } else {
            format!("Nenhum container com \"{filter}\". Chame docker_ps sem filter para ver todos.")
        });
    }
    Ok(truncate_output(format!(
        "NOME\tIMAGEM\tESTADO\tPORTAS\tCOMPOSE\n{}",
        rows.join("\n")
    )))
}

/// Rows whose name, image or Compose project has `filter`.
fn filter_rows<'a>(list: &'a str, filter: &str) -> Vec<&'a str> {
    let filter = filter.to_lowercase();
    list.lines()
        .filter(|line| !line.trim().is_empty())
        .filter(|line| {
            let columns: Vec<&str> = line.split('\t').collect();
            [0, 1, 4]
                .iter()
                .filter_map(|index| columns.get(*index))
                .any(|column| column.to_lowercase().contains(&filter))
        })
        .collect()
}

/// Lines searched when only the matching ones are wanted.
const SEARCHED_LOG_LINES: usize = 5000;

pub(crate) fn logs(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    let wanted = arguments["tail"]
        .as_u64()
        .unwrap_or(DEFAULT_LOG_LINES)
        .max(1);
    let wanted = usize::try_from(wanted).unwrap_or(usize::MAX);
    let contains = string_arg(arguments, "contains").map(str::to_lowercase);
    let read = if contains.is_some() {
        wanted.max(SEARCHED_LOG_LINES)
    } else {
        wanted
    }
    .to_string();
    let mut args = vec!["logs", "--tail", read.as_str(), "--timestamps"];
    if let Some(since) = string_arg(arguments, "since") {
        args.extend(["--since", since]);
    }
    args.extend(["--", container]);
    let output = match run_docker_raw(&args, Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .map_err(RunError::text)?
    {
        output if output.status.success() => output,
        output => return format_output(&output),
    };
    let mut lines = merge_by_time(
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    );
    if let Some(contains) = &contains {
        lines.retain(|line| line.to_lowercase().contains(contains));
    }
    let skip = lines.len().saturating_sub(wanted);
    if lines.is_empty() {
        return Ok(match contains {
            Some(_) => "Nenhuma linha com esse texto nas linhas recentes.".to_owned(),
            None => "O container não escreveu nada nesse período.".to_owned(),
        });
    }
    Ok(truncate_output(lines.split_off(skip).join("\n")))
}

/// Puts back in order the lines Docker split between the two streams. A line without a timestamp
/// belongs to the one before it.
fn merge_by_time(stdout: &str, stderr: &str) -> Vec<String> {
    fn stamped<'a>(text: &'a str, stream: &'static str) -> Vec<(&'a str, String)> {
        let mut time = "";
        text.lines()
            .map(|line| {
                if let Some((start, _)) = line.split_once(' ')
                    && start.ends_with('Z')
                    && start.starts_with(|first: char| first.is_ascii_digit())
                {
                    time = start;
                }
                (time, format!("{stream}{line}"))
            })
            .collect()
    }
    let mut lines = stamped(stdout, "");
    lines.extend(stamped(stderr, "[stderr] "));
    lines.sort_by(|left, right| left.0.cmp(right.0));
    lines.into_iter().map(|(_, line)| line).collect()
}

pub(crate) fn control(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    let operation = required_string(arguments, "operation")?;
    if !CONTROL_OPERATIONS.contains(&operation) {
        return Err(format!(
            "operação inválida: {operation}. Use uma de: {}",
            CONTROL_OPERATIONS.join(", ")
        ));
    }
    if operation == "remove" {
        if !flag(arguments, "confirm") {
            return Err(format!(
                "remover {container} exige confirm: true, porque apaga o que foi gravado dentro \
                 dele. Confirme com o usuário antes."
            ));
        }
        // Without --force Docker refuses a running container.
        run_docker(&["rm", "--", container])?;
        return Ok(format!("Container {container} removido."));
    }
    run_docker(&[operation, "--", container])?;
    let state = run_docker(&["inspect", "--format", "{{.State.Status}}", "--", container])?;
    Ok(format!("Container {container}: {}", state.trim()))
}

pub(crate) fn inspect(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    let Some(path) = string_arg(arguments, "path") else {
        return run_docker(&["inspect", "--", container]);
    };
    let output = run_docker_raw(
        &["inspect", "--", container],
        Duration::from_secs(DEFAULT_TIMEOUT_SECS),
    )
    .map_err(RunError::text)?;
    if !output.status.success() {
        return format_output(&output);
    }
    let found: Value = serde_json::from_slice(&output.stdout)
        .map_err(|err| format!("resposta inesperada do docker: {err}"))?;
    let part = part_at(&found[0], path)?;
    serde_json::to_string_pretty(part)
        .map(truncate_output)
        .map_err(|err| err.to_string())
}

/// The value at a dotted `path`; an error lists what exists at the point it stops.
fn part_at<'a>(value: &'a Value, path: &str) -> Result<&'a Value, String> {
    let mut current = value;
    for step in path.trim_start_matches('.').split('.') {
        let next = match current {
            Value::Array(items) => step.parse().ok().and_then(|index: usize| items.get(index)),
            Value::Object(fields) => fields.get(step),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
        };
        current = next.ok_or_else(|| {
            let options = match current {
                Value::Object(fields) => fields.keys().cloned().collect::<Vec<_>>().join(", "),
                Value::Array(items) => format!("índices de 0 a {}", items.len().saturating_sub(1)),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
                    "nada abaixo disto".to_owned()
                }
            };
            format!("{step} não existe em {path}. Disponível nesse ponto: {options}")
        })?;
    }
    Ok(current)
}

pub(crate) fn stats(arguments: &Value) -> ToolResult {
    let mut args = vec!["stats", "--no-stream"];
    if let Some(container) = string_arg(arguments, "container") {
        args.extend(["--", container]);
    }
    run_docker(&args)
}

pub(crate) fn images(_arguments: &Value) -> ToolResult {
    run_docker(&[
        "images",
        "--format",
        "table {{.Repository}}:{{.Tag}}\t{{.ID}}\t{{.Size}}\t{{.CreatedSince}}",
    ])
}

/// `docker exec` has no `--` separator before the container, so an option there would be obeyed.
fn reject_option<'a>(name: &str, value: &'a str) -> Result<&'a str, String> {
    if value.starts_with('-') {
        return Err(format!("{name} inválido: {value} (não pode começar com -)"));
    }
    Ok(value)
}

pub(crate) fn exec(arguments: &Value) -> ToolResult {
    let container = reject_option("container", required_string(arguments, "container")?)?;
    let command: Vec<&str> = arguments
        .get("command")
        .and_then(Value::as_array)
        .map(|parts| parts.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if command.is_empty() {
        return Err(
            "command precisa ser uma lista com o programa e os argumentos, ex.: [\"ls\", \"-la\"]"
                .to_owned(),
        );
    }
    let mut args = vec!["exec"];
    if let Some(workdir) = string_arg(arguments, "workdir") {
        args.extend(["--workdir", reject_option("workdir", workdir)?]);
    }
    args.push(container);
    args.extend(command);
    let timeout = arguments
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .clamp(1, MAX_TIMEOUT_SECS);
    run_docker_within(&args, Duration::from_secs(timeout)).map_err(|error| match error {
        RunError::Failed(text) => text,
        RunError::TimedOut(text) => format!(
            "{text}\nO comando pode continuar rodando dentro do container. Para comandos longos, \
             aumente timeout_secs."
        ),
    })
}

fn run_docker(args: &[&str]) -> ToolResult {
    run_docker_within(args, Duration::from_secs(DEFAULT_TIMEOUT_SECS)).map_err(RunError::text)
}

enum RunError {
    Failed(String),
    TimedOut(String),
}

impl RunError {
    fn text(self) -> String {
        match self {
            Self::Failed(text) | Self::TimedOut(text) => text,
        }
    }
}

fn run_docker_within(args: &[&str], timeout: Duration) -> Result<String, RunError> {
    let output = run_docker_raw(args, timeout)?;
    format_output(&output).map_err(RunError::Failed)
}

fn run_docker_raw(args: &[&str], timeout: Duration) -> Result<Output, RunError> {
    let mut command = docker_command();
    command.args(args);
    let finished = run_with_timeout(command, timeout).map_err(|err| {
        RunError::Failed(format!(
            "não foi possível executar o docker: {err}. O Docker está instalado?"
        ))
    })?;
    match finished {
        Finished::Exited(output) => Ok(output),
        Finished::TimedOut(output) => Err(RunError::TimedOut(truncate_output(format!(
            "o docker não terminou em {}s e foi interrompido.\n{}{}",
            timeout.as_secs(),
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout),
        )))),
    }
}

enum Finished {
    Exited(Output),
    /// The process was killed; the output is what it had written until then.
    TimedOut(Output),
}

fn run_with_timeout(mut command: Command, timeout: Duration) -> io::Result<Finished> {
    // How long the pipes may stay open after the process ended, held by a process it started.
    const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
    const CHECK_INTERVAL: Duration = Duration::from_millis(20);

    // An inherited stdin would let the child read the client's messages.
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().map(Capture::start);
    let stderr = child.stderr.take().map(Capture::start);
    let deadline = Instant::now() + timeout;
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait()? {
            break (status, false);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break (child.wait()?, true);
        }
        thread::sleep(CHECK_INTERVAL);
    };
    let drained = Instant::now() + DRAIN_TIMEOUT;
    while [&stdout, &stderr]
        .into_iter()
        .flatten()
        .any(|capture| !capture.reader.is_finished())
        && Instant::now() < drained
    {
        thread::sleep(CHECK_INTERVAL);
    }
    let output = Output {
        status,
        stdout: stdout.map(Capture::take).unwrap_or_default(),
        stderr: stderr.map(Capture::take).unwrap_or_default(),
    };
    Ok(if timed_out {
        Finished::TimedOut(output)
    } else {
        Finished::Exited(output)
    })
}

/// Reads a pipe on its own thread, so neither stream can fill up and block the process.
struct Capture {
    bytes: Arc<Mutex<Vec<u8>>>,
    reader: thread::JoinHandle<()>,
}

impl Capture {
    fn start(mut pipe: impl Read + Send + 'static) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let shared = bytes.clone();
        let reader = thread::spawn(move || {
            let mut chunk = [0; 8192];
            loop {
                let read = match pipe.read(&mut chunk) {
                    Ok(0) => return,
                    Ok(read) => read,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => return,
                };
                let Ok(mut bytes) = shared.lock() else {
                    return;
                };
                bytes.extend_from_slice(&chunk[..read]);
                if bytes.len() > 2 * MAX_CAPTURED_BYTES {
                    let excess = bytes.len() - MAX_CAPTURED_BYTES;
                    bytes.drain(..excess);
                }
            }
        });
        Self { bytes, reader }
    }

    fn take(self) -> Vec<u8> {
        self.bytes
            .lock()
            .map(|mut bytes| std::mem::take(&mut *bytes))
            .unwrap_or_default()
    }
}

fn format_output(output: &Output) -> ToolResult {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        let text = if stderr.trim().is_empty() {
            stdout.into_owned()
        } else {
            format!("{stdout}\n[stderr]\n{stderr}")
        };
        return Ok(truncate_output(text));
    }
    let mut text = format!("docker saiu com {}\n{stderr}{stdout}", output.status);
    if let Some(hint) = failure_hint(&stderr) {
        text = format!("{}\n{hint}", text.trim_end());
    }
    Err(truncate_output(text))
}

/// What to do about the failures Docker explains poorly.
fn failure_hint(stderr: &str) -> Option<&'static str> {
    if is_daemon_unreachable(stderr) {
        return Some(
            "O Docker Engine não está respondendo: peça ao usuário para abrir o Docker Desktop.",
        );
    }
    let stderr = stderr.to_lowercase();
    if stderr.contains("no such container") || stderr.contains("no such object") {
        Some("Veja os nomes em docker_ps.")
    } else if stderr.contains("is not running") {
        Some("O container está parado. Inicie-o com docker_control e operation start.")
    } else if stderr.contains("cannot remove") || stderr.contains("container is running") {
        Some("Pare o container antes, com docker_control e operation stop.")
    } else if stderr.contains("port is already allocated") {
        Some("Outro programa usa a porta. Veja em docker_ps se é outro container.")
    } else {
        None
    }
}

fn is_daemon_unreachable(stderr: &str) -> bool {
    let stderr = stderr.to_lowercase();
    stderr.contains("cannot connect to the docker daemon")
        || stderr.contains("error during connect")
        || stderr.contains("docker_engine")
}

fn docker_command() -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut command = Command::new("docker");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Keeps a console window from flashing when the agent host has none.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
#[path = "docker_tests.rs"]
mod tests;
