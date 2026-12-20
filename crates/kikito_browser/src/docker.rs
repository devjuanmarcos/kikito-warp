//! Docker tools, backed by the `docker` CLI so they work whether or not Kikito is open.

use std::process::{Command, Output};

use serde_json::{Value, json};

use crate::tools::{ToolResult, required_string, truncate_output};

const DEFAULT_LOG_LINES: u64 = 200;
const CONTROL_OPERATIONS: &[&str] = &["start", "stop", "restart", "pause", "unpause"];

pub(crate) fn ps_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "all": { "type": "boolean", "description": "Incluir containers parados (padrão: true)." },
        },
    })
}

pub(crate) fn container_schema() -> Value {
    json!({
        "type": "object",
        "properties": { "container": { "type": "string", "description": "Nome ou id." } },
        "required": ["container"],
    })
}

pub(crate) fn logs_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string", "description": "Nome ou id." },
            "tail": { "type": "integer", "description": "Linhas finais (padrão: 200)." },
            "since": { "type": "string", "description": "Ex.: 10m, 2h, 2026-12-05T10:00:00." },
        },
        "required": ["container"],
    })
}

pub(crate) fn control_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string", "description": "Nome ou id." },
            "operation": { "type": "string", "enum": CONTROL_OPERATIONS },
        },
        "required": ["container", "operation"],
    })
}

pub(crate) fn exec_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string", "description": "Nome ou id." },
            "command": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Comando e argumentos, ex.: [\"psql\", \"-U\", \"postgres\", \"-c\", \"select 1\"].",
            },
            "workdir": { "type": "string", "description": "Diretório de trabalho opcional." },
        },
        "required": ["container", "command"],
    })
}

pub(crate) fn ps(arguments: &Value) -> ToolResult {
    let all = arguments
        .get("all")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut args = vec![
        "ps",
        "--format",
        "table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}",
    ];
    if all {
        args.push("--all");
    }
    run_docker(&args)
}

pub(crate) fn logs(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    let tail = arguments
        .get("tail")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LOG_LINES)
        .to_string();
    let mut args = vec!["logs", "--tail", tail.as_str(), "--timestamps"];
    if let Some(since) = crate::tools::string_arg(arguments, "since") {
        args.extend(["--since", since]);
    }
    args.extend(["--", container]);
    run_docker(&args)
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
    run_docker(&[operation, "--", container])
}

pub(crate) fn inspect(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    run_docker(&["inspect", "--", container])
}

pub(crate) fn stats(_arguments: &Value) -> ToolResult {
    run_docker(&["stats", "--no-stream"])
}

pub(crate) fn images(_arguments: &Value) -> ToolResult {
    run_docker(&[
        "images",
        "--format",
        "table {{.Repository}}:{{.Tag}}\t{{.ID}}\t{{.Size}}\t{{.CreatedSince}}",
    ])
}

pub(crate) fn exec(arguments: &Value) -> ToolResult {
    let container = required_string(arguments, "container")?;
    let command: Vec<&str> = arguments
        .get("command")
        .and_then(Value::as_array)
        .map(|parts| parts.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if command.is_empty() {
        return Err("parâmetro obrigatório ausente: command".to_owned());
    }
    let mut args = vec!["exec"];
    if let Some(workdir) = crate::tools::string_arg(arguments, "workdir") {
        args.extend(["--workdir", workdir]);
    }
    args.push(container);
    args.extend(command);
    run_docker(&args)
}

fn run_docker(args: &[&str]) -> ToolResult {
    let output = docker_command().args(args).output().map_err(|err| {
        format!("não foi possível executar o docker: {err}. O Docker está instalado?")
    })?;
    format_output(&output)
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
    if is_daemon_unreachable(&stderr) {
        text.push_str(
            "\nO Docker Engine não está respondendo: abra o Docker Desktop e tente de novo.",
        );
    }
    Err(truncate_output(text))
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
