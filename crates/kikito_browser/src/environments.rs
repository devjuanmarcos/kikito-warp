//! Tools over the development environments of a Kikito project. The file is read and written here;
//! starting, stopping and the live state belong to the open Kikito.

use std::path::PathBuf;

use kikito_environments::{
    Environment, detect, environment_yaml, is_trusted, load_project, project_file,
    project_with_environments, update_project,
};
use serde_json::{Value, json};

use crate::tools::{ToolResult, required_string, string_arg};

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
            "name": { "type": "string", "description": "Nome do ambiente; sem ele, todos." },
            "project": project_property(),
            "instance_id": crate::kikito::instance_property(),
        },
    })
}

pub(crate) fn run_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Nome do ambiente, como em ambientes_list." },
            "project": project_property(),
            "instance_id": crate::kikito::instance_property(),
        },
        "required": ["name"],
    })
}

pub(crate) fn save_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "environment": {
                "type": "object",
                "description": "Ambiente completo; substitui o que tiver o mesmo nome.",
                "properties": {
                    "nome": { "type": "string" },
                    "instrucoes": { "type": "string", "description": "O que quem inicia precisa saber." },
                    "servicos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "nome": { "type": "string" },
                                "tipo": {
                                    "type": "string",
                                    "enum": ["container", "comando", "preparacao"],
                                    "description": "preparacao roda e termina, como migrations.",
                                },
                                "pasta": { "type": "string", "description": "Relativa ao projeto; vazia para a raiz." },
                                "comando": {
                                    "type": "string",
                                    "description": "{porta} vira a porta deste serviço e {Outro serviço.porta}, a de outro.",
                                },
                                "porta": { "type": "integer" },
                                "depois_de": {
                                    "type": "array",
                                    "items": { "type": "string" },
                                    "description": "Serviços que precisam estar prontos antes.",
                                },
                                "pronto": {
                                    "type": "string",
                                    "description": "porta, termina, saudavel (container), aberto, um caminho (/api/health) ou http://…",
                                },
                                "limite_segundos": { "type": "integer" },
                                "variaveis": {
                                    "type": "object",
                                    "description": "Variáveis de ambiente; aceitam {porta} e {Outro serviço.porta}. Não coloque segredos: o arquivo vai para o Git.",
                                },
                                "instrucoes": { "type": "string" },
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
    control(arguments, "status")
}

pub(crate) fn start(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    control(arguments, "start")
}

pub(crate) fn stop(arguments: &Value) -> ToolResult {
    required_string(arguments, "name")?;
    control(arguments, "stop")
}

fn control(arguments: &Value, operation: &str) -> ToolResult {
    let mut action = json!({
        "action": "surface.environment.run",
        "params": {
            "operation": operation,
            "project": project_folder(arguments)?,
        },
    });
    if let Some(name) = string_arg(arguments, "name") {
        action["params"]["name"] = json!(name);
    }
    if let Some(instance) = string_arg(arguments, "instance_id") {
        action["instance_id"] = json!(instance);
    }
    crate::kikito::action(&action)
}

fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value).map_err(|err| err.to_string())
}

#[cfg(test)]
#[path = "environments_tests.rs"]
mod tests;
