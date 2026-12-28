//! Tools over the development environments of a Kikito project. The file is read and written here;
//! starting, stopping and the live state belong to the open Kikito.

use std::path::PathBuf;

use std::thread;
use std::time::{Duration, Instant};

use kikito_environments::{
    Environment, detect, environment_yaml, is_trusted, load_project, project_file,
    project_with_environments, update_project,
};
use local_control::{ActionKind, TargetSelector};
use serde_json::{Value, json};

use crate::tools::{ToolResult, flag, required_string, string_arg};

const MAX_WAIT_SECS: u64 = 600;
const DEFAULT_LOG_LINES: u64 = 100;
const MAX_LOG_LINES: u64 = 2000;
/// State the open Kikito reports while services are still getting ready.
const STARTING: &str = "iniciando";
const STOPPED: &str = "parado";
/// Start of the state of an environment whose commands the user has not agreed with yet.
const WAITING_FOR_USER: &str = "esperando";

fn project_property() -> Value {
    json!({
        "type": "string",
        "description": "Pasta do projeto. Padrão: o projeto do diretório onde o agente foi aberto.",
    })
}

pub(crate) fn project_schema() -> Value {
    json!({ "type": "object", "properties": { "project": project_property() } })
}

pub(crate) fn status_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Nome do ambiente. Padrão: todos." },
            "wait_secs": wait_property(),
            "project": project_property(),
            "instance_id": crate::kikito::instance_property(),
        },
    })
}

fn wait_property() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "maximum": MAX_WAIT_SECS,
        "description": "Segundos a esperar os serviços terminarem de iniciar. Volta antes se algum \
                        falhar. Padrão: 0.",
    })
}

fn name_property() -> Value {
    json!({ "type": "string", "description": "Nome do ambiente, como em ambientes_list." })
}

fn service_property() -> Value {
    json!({ "type": "string", "description": "Nome do serviço, como em ambientes_status." })
}

/// `properties` plus the ones every tool on one environment of the open Kikito takes.
fn environment_schema(properties: Value, required: &[&str]) -> Value {
    let mut properties = properties;
    properties["name"] = name_property();
    properties["project"] = project_property();
    properties["instance_id"] = crate::kikito::instance_property();
    json!({ "type": "object", "properties": properties, "required": required })
}

pub(crate) fn start_schema() -> Value {
    environment_schema(json!({ "wait_secs": wait_property() }), &["name"])
}

pub(crate) fn run_schema() -> Value {
    environment_schema(json!({}), &["name"])
}

pub(crate) fn logs_schema() -> Value {
    environment_schema(
        json!({
            "service": {
                "type": "string",
                "description": "Nome do serviço, como em ambientes_status. Padrão: todos juntos, \
                                por horário.",
            },
            "tail": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LOG_LINES,
                "description": "Linhas finais. Padrão: 100.",
            },
        }),
        &["name"],
    )
}

pub(crate) fn restart_schema() -> Value {
    environment_schema(
        json!({ "service": service_property(), "wait_secs": wait_property() }),
        &["name", "service"],
    )
}

pub(crate) fn remove_schema() -> Value {
    environment_schema(
        json!({
            "confirm": {
                "type": "boolean",
                "description": "true, depois que o usuário concordar em apagar o ambiente.",
            },
        }),
        &["name", "confirm"],
    )
}

pub(crate) fn save_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "environment": {
                "type": "object",
                "description": "Ambiente completo; substitui o que tiver o mesmo nome.",
                "properties": {
                    "nome": { "type": "string", "description": "Nome do ambiente, único no projeto." },
                    "instrucoes": { "type": "string", "description": "O que quem inicia precisa saber." },
                    "servicos": {
                        "type": "array",
                        "description": "Serviços do ambiente, cada um em um terminal.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "nome": { "type": "string", "description": "Nome do serviço, único no ambiente." },
                                "tipo": {
                                    "type": "string",
                                    "enum": ["container", "comando", "preparacao"],
                                    "description": "preparacao roda e termina, como migrations. Para um container que já existe, use container com o comando docker start NOME: o Kikito acompanha o container e o para junto com o ambiente.",
                                },
                                "pasta": { "type": "string", "description": "Relativa ao projeto; vazia para a raiz." },
                                "comando": {
                                    "type": "string",
                                    "description": "{porta} vira a porta deste serviço e {Outro serviço.porta}, a de outro.",
                                },
                                "porta": { "type": "integer", "description": "Porta em que o serviço responde." },
                                "depois_de": {
                                    "type": "array",
                                    "items": { "type": "string", "description": "Nome de um serviço deste ambiente." },
                                    "description": "Serviços que precisam estar prontos antes.",
                                },
                                "pronto": {
                                    "type": "string",
                                    "description": "porta, termina, saudavel (container), aberto, um caminho (/api/health) ou http://…",
                                },
                                "limite_segundos": { "type": "integer", "description": "Tempo máximo para ficar pronto. Padrão: o do Kikito." },
                                "reiniciar": {
                                    "type": "integer",
                                    "minimum": 0,
                                    "maximum": 10,
                                    "description": "Quantas vezes seguidas o Kikito roda de novo um comando que ficou pronto e caiu. Padrão: 0, não reinicia. Só para tipo comando.",
                                },
                                "variaveis": {
                                    "type": "object",
                                    "description": "Variáveis de ambiente; aceitam {porta} e {Outro serviço.porta}. Não coloque segredos: o arquivo vai para o Git.",
                                },
                                "instrucoes": { "type": "string", "description": "Observação sobre este serviço." },
                            },
                            "required": ["nome", "comando"],
                        },
                    },
                },
                "required": ["nome", "servicos"],
            },
            "project": project_property(),
        },
        "required": ["environment"],
    })
}

/// The given project, or the closest one around the current directory: first one that already has
/// environments, then what Kikito or git marks as a project.
fn project_folder(arguments: &Value) -> Result<PathBuf, String> {
    if string_arg(arguments, "project").is_none()
        && let Some(project) = std::env::current_dir()
            .ok()
            .and_then(|current| project_with_environments(&current))
    {
        return Ok(project);
    }
    crate::designs::project_folder(arguments)
}

pub(crate) fn list(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let contents = load_project(&project).map_err(|err| format!("{err:#}"))?;
    let environments: Vec<Value> = contents
        .environments
        .iter()
        .map(|environment| {
            json!({
                "environment": environment,
                "trusted": is_trusted(&project, environment),
                "problem": environment.validate().err().map(|err| format!("{err:#}")),
            })
        })
        .collect();
    pretty(&json!({
        "file": project_file(&project),
        "environments": environments,
    }))
}

pub(crate) fn find(arguments: &Value) -> ToolResult {
    let project = project_folder(arguments)?;
    let services: Vec<Value> = detect(&project, &project)
        .into_iter()
        .map(|found| {
            json!({
                "service": found.service,
                "suggested": found.selected,
                "note": found.note,
            })
        })
        .collect();
    pretty(&json!({ "project": project, "services": services }))
}

pub(crate) fn save(arguments: &Value) -> ToolResult {
    let environment = parse_environment(arguments)?;
    let project = project_folder(arguments)?;
    let replaced = update_project(&project, |contents| {
        let known = contents
            .environments
            .iter_mut()
            .find(|known| known.name == environment.name);
        Ok(match known {
            Some(known) => {
                *known = environment.clone();
                true
            }
            None => {
                contents.environments.push(environment.clone());
                false
            }
        })
    })
    .map_err(|err| format!("{err:#}"))?;
    let next = if is_trusted(&project, &environment) {
        "Os comandos não mudaram desde que o usuário os aprovou; ambientes_start já pode iniciar."
    } else {
        "No primeiro início, o Kikito mostra os comandos ao usuário e espera ele confiar."
    };
    pretty(&json!({
        "file": project_file(&project),
        "replaced": replaced,
        "saved": environment_yaml(&environment),
        "next": next,
    }))
}

pub(crate) fn parse_environment(arguments: &Value) -> Result<Environment, String> {
    let environment = arguments
        .get("environment")
        .ok_or("parâmetro obrigatório ausente: environment")?;
    let environment: Environment = serde_json::from_value(environment.clone())
        .map_err(|err| format!("ambiente inválido: {err}"))?;
    environment
        .validate()
        .map_err(|err| format!("ambiente inválido: {err:#}"))?;
    Ok(environment)
}

pub(crate) fn status(arguments: &Value) -> ToolResult {
    let state = control(arguments, "status")?;
    settle(arguments, state, |state| {
        state == STARTING || state.starts_with(WAITING_FOR_USER)
    })
}

pub(crate) fn start(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    let state = control(arguments, "start")?;
    // The agent has to tell the user about the request before waiting for the answer.
    settle(arguments, state, |state| state == STARTING)
}

pub(crate) fn stop(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    pretty(&control(arguments, "stop")?)
}

pub(crate) fn logs(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    let report = control(arguments, "logs")?;
    let output = report["output"].as_str().unwrap_or_default().trim_end();
    let mut text = format!(
        "{} — {}\n",
        report["service"].as_str().unwrap_or_default(),
        report["state"].as_str().unwrap_or_default()
    );
    if let Some(note) = report["note"].as_str() {
        text.push_str(&format!("{note}\n"));
    }
    text.push('\n');
    text.push_str(if output.is_empty() {
        "(sem saída até agora)"
    } else {
        output
    });
    Ok(crate::tools::truncate_output(text))
}

pub(crate) fn restart(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    required_string(arguments, "service")?;
    let state = control(arguments, "restart")?;
    settle(arguments, state, |state| state == STARTING)
}

pub(crate) fn remove(arguments: &Value) -> ToolResult {
    let name = required_string(arguments, "name")?;
    if !flag(arguments, "confirm") {
        return Err(format!(
            "apagar o ambiente {name} exige confirm: true. Confirme com o usuário antes."
        ));
    }
    let project = project_folder(arguments)?;
    // Without a Kikito that knows the project, nothing it started can be running.
    if let Ok(state) = control(arguments, "status")
        && let Some(running) = states(&state).into_iter().find(|state| *state != STOPPED)
    {
        return Err(format!(
            "o ambiente {name} está em uso ({running}). Pare-o com ambientes_stop antes de apagar."
        ));
    }
    let removed = update_project(&project, |contents| {
        let index = contents
            .environments
            .iter()
            .position(|known| known.name == name);
        let names: Vec<String> = contents
            .environments
            .iter()
            .map(|known| known.name.clone())
            .collect();
        match index {
            Some(index) => Ok(Ok(contents.environments.remove(index))),
            None => Ok(Err(names)),
        }
    })
    .map_err(|err| format!("{err:#}"))?;
    match removed {
        // The definition goes back to the agent, so a removal by mistake can be undone.
        Ok(environment) => pretty(&json!({
            "file": project_file(&project),
            "removed": environment,
        })),
        Err(names) => Err(unknown_environment(name, &names)),
    }
}

fn unknown_environment(name: &str, known: &[String]) -> String {
    if known.is_empty() {
        "o projeto não tem ambientes salvos. Monte um com ambientes_detect e ambientes_save."
            .to_owned()
    } else {
        format!(
            "ambiente {name} não encontrado. Os salvos são: {}",
            known.join(", ")
        )
    }
}

fn states(report: &Value) -> Vec<&str> {
    report["environments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|environment| environment["state"].as_str())
        .collect()
}

/// Asks again until no state is one to wait for or `wait_secs` runs out.
fn settle(arguments: &Value, state: Value, is_pending: impl Fn(&str) -> bool) -> ToolResult {
    const INTERVAL: Duration = Duration::from_secs(1);
    let wait = arguments["wait_secs"]
        .as_u64()
        .unwrap_or_default()
        .min(MAX_WAIT_SECS);
    let deadline = Instant::now() + Duration::from_secs(wait);
    let mut state = state;
    while states(&state).into_iter().any(&is_pending) && Instant::now() < deadline {
        thread::sleep(INTERVAL);
        state = control(arguments, "status")?;
    }
    if let Some(next) = next_step(&states(&state)) {
        state["next"] = json!(next);
    }
    pretty(&state)
}

fn next_step(states: &[&str]) -> Option<&'static str> {
    if states
        .iter()
        .any(|state| state.starts_with(WAITING_FOR_USER))
    {
        Some(
            "Peça ao usuário para conferir os comandos no painel Ambientes, que está aberto, e \
             clicar em confiar. O pedido fica aberto até ele responder. Depois, rode \
             ambientes_status com wait_secs para esperar a resposta.",
        )
    } else if states.contains(&"precisa de atenção") {
        Some("Leia ambientes_logs do serviço com problema, corrija e use ambientes_restart.")
    } else if states.contains(&STARTING) {
        Some("Ainda iniciando. Rode ambientes_status com wait_secs para esperar.")
    } else {
        None
    }
}

fn control(arguments: &Value, operation: &str) -> Result<Value, String> {
    let project = project_folder(arguments)?;
    let mut params = json!({ "operation": operation, "project": project });
    for name in ["name", "service"] {
        if let Some(value) = string_arg(arguments, name) {
            params[name] = json!(value);
        }
    }
    if operation == "logs" {
        let tail = arguments["tail"].as_u64().unwrap_or(DEFAULT_LOG_LINES);
        params["tail"] = json!(tail.clamp(1, MAX_LOG_LINES));
    }
    let state = crate::kikito::perform(
        ActionKind::SurfaceEnvironmentRun,
        params,
        TargetSelector::default(),
        arguments,
    )?;
    if let Some(name) = string_arg(arguments, "name")
        && state["environments"].as_array().is_some_and(Vec::is_empty)
    {
        let known: Vec<String> = load_project(&project)
            .map(|contents| contents.environments)
            .unwrap_or_default()
            .into_iter()
            .map(|environment| environment.name)
            .collect();
        return Err(unknown_environment(name, &known));
    }
    Ok(state)
}

fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value).map_err(|err| err.to_string())
}

#[cfg(test)]
#[path = "environments_tests.rs"]
mod tests;
