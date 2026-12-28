//! Tools that drive the running Kikito Terminal through its local control plane.

use local_control::catalog::ActionParameterSpec;
use local_control::client::send_request;
use local_control::discovery::list_instances;
use local_control::protocol::ControlResponse;
use local_control::{
    Action, ActionKind, ControlError, ErrorCode, InstanceRecord, RequestEnvelope, TargetSelector,
};
use serde_json::{Value, json};

use crate::tools::{ToolResult, string_arg};

/// Channels whose instances this server will drive, the Kikito (OSS) build first.
const CHANNELS: &[&str] = &["warp-oss", "local", "dev", "stable", "preview"];

const NOT_RUNNING: &str = "Nenhum Kikito Terminal com controle local ativo foi encontrado. Abra o \
Kikito (versão com controle local no Windows) e confira em Configurações > Scripting que o \
controle local está ativado.";

pub(crate) fn instance_property() -> Value {
    json!({
        "type": "string",
        "description": "Instância alvo (de kikito_status). Padrão: a mais recente.",
    })
}

pub(crate) fn actions_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "filter": {
                "type": "string",
                "description": "Só ações com este texto no nome (ex.: tab, theme, surface).",
            },
            "instance_id": instance_property(),
        },
    })
}

pub(crate) fn action_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "description": "Nome da ação, como em kikito_actions (ex.: tab.list).",
            },
            "params": {
                "type": "object",
                "description": "Parâmetros da ação, no formato que kikito_actions mostra. Ex.: \
                                {\"text\": \"git status\"} para input.insert. Padrão: {}.",
            },
            "target": {
                "type": "object",
                "description": "Alvo opcional. Padrão: a janela, a aba e o painel ativos. Formato: {\"window\"|\"tab\"|\"pane\"|\"session\": \
                                {\"type\": \"active\"|\"id\"|\"index\"|\"title\", ...}}. \
                                Ex.: {\"tab\": {\"type\": \"index\", \"index\": 0}}.",
            },
            "instance_id": instance_property(),
        },
        "required": ["action"],
    })
}

fn running_instances() -> Vec<InstanceRecord> {
    let mut instances: Vec<InstanceRecord> = CHANNELS
        .iter()
        .flat_map(|channel| list_instances(channel))
        .collect();
    instances.sort_by_key(|record| std::cmp::Reverse(record.started_at));
    instances
}

fn select_instance(arguments: &Value) -> Result<InstanceRecord, String> {
    let instances = running_instances();
    match string_arg(arguments, "instance_id") {
        Some(id) => instances
            .into_iter()
            .find(|record| record.instance_id.0 == id)
            .ok_or_else(|| {
                format!("instância {id} não encontrada. Veja as abertas em kikito_status.")
            }),
        None => instances
            .into_iter()
            .next()
            .ok_or_else(|| NOT_RUNNING.to_owned()),
    }
}

pub(crate) fn status(_arguments: &Value) -> ToolResult {
    let instances = running_instances();
    if instances.is_empty() {
        return Err(NOT_RUNNING.to_owned());
    }
    let list: Vec<Value> = instances
        .iter()
        .map(|record| {
            json!({
                "instance_id": record.instance_id.0,
                "channel": record.channel,
                "app_version": record.app_version,
                "pid": record.pid,
                "started_at": record.started_at,
                "executable_path": record.executable_path,
            })
        })
        .collect();
    pretty(&json!({ "instances": list }))
}

pub(crate) fn actions(arguments: &Value) -> ToolResult {
    let instance = select_instance(arguments)?;
    let filter = string_arg(arguments, "filter")
        .unwrap_or_default()
        .to_lowercase();
    let actions: Vec<Value> = instance
        .actions
        .iter()
        .filter(|metadata| metadata.name.contains(&filter))
        .map(|metadata| {
            json!({
                "name": metadata.name,
                "target": metadata.target_scope,
                "params": params_example(metadata.parameter_spec),
                "result": metadata.result_spec,
            })
        })
        .collect();
    if actions.is_empty() {
        return Err(format!(
            "nenhuma ação com \"{filter}\" no nome. Chame kikito_actions sem filter para ver todas."
        ));
    }
    pretty(&json!({ "actions": actions }))
}

/// Names of the known actions closest to one that does not exist.
fn similar_actions(name: &str) -> Vec<&'static str> {
    let words: Vec<&str> = name
        .split(['.', '_', '-', ' '])
        .filter(|word| word.len() > 2)
        .collect();
    let mut known: Vec<(usize, &str)> = ActionKind::ALL
        .iter()
        .map(|kind| kind.as_str())
        .map(|known| {
            let matches = words
                .iter()
                .filter(|word| word.get(..3).is_some_and(|start| known.contains(start)))
                .count();
            let same_group = words.first() == known.split('.').next().as_ref();
            (matches + usize::from(same_group) * 2, known)
        })
        .filter(|(matches, _)| *matches > 0)
        .collect();
    known.sort_by_key(|(matches, _)| std::cmp::Reverse(*matches));
    known.into_iter().take(6).map(|(_, known)| known).collect()
}

pub(crate) fn action(arguments: &Value) -> ToolResult {
    let name = crate::tools::required_string(arguments, "action")?;
    let kind: ActionKind =
        serde_json::from_value(Value::String(name.to_owned())).map_err(|_| {
            let similar = similar_actions(name);
            if similar.is_empty() {
                format!("ação desconhecida: {name}. Veja os nomes em kikito_actions.")
            } else {
                format!(
                    "ação desconhecida: {name}. Parecidas: {}. Veja todas em kikito_actions.",
                    similar.join(", ")
                )
            }
        })?;
    let params = match arguments.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(params) => params.clone(),
    };
    let target = match arguments.get("target") {
        None | Some(Value::Null) => TargetSelector::default(),
        Some(target) => serde_json::from_value(target.clone())
            .map_err(|err| format!("target inválido: {err}. {TARGET_FORMAT}"))?,
    };
    let data = perform(kind, params, target, arguments)?;
    pretty(&json!({ "status": "ok", "data": data }))
}

const TARGET_FORMAT: &str = "Formato: {\"tab\": {\"type\": \"index\", \"index\": 0}} ou \
{\"tab\": {\"type\": \"id\", \"id\": \"...\"}}, com window, tab, pane ou session. Os ids vêm de \
window.list, tab.list, pane.list e session.list.";

/// Runs an action in the instance `arguments` name and returns its data.
pub(crate) fn perform(
    kind: ActionKind,
    params: Value,
    target: TargetSelector,
    arguments: &Value,
) -> Result<Value, String> {
    let instance = select_instance(arguments)?;
    if !instance
        .actions
        .iter()
        .any(|known| known.name == kind.as_str())
    {
        return Err(format!(
            "o Kikito aberto (versão {}) ainda não tem {}. Atualize-o: veja kikito_update_check.",
            instance.app_version.as_deref().unwrap_or("desconhecida"),
            kind.as_str()
        ));
    }
    let mut request = RequestEnvelope::new(Action { kind, params });
    request.target = target;
    let response = send_request(&instance, &request).map_err(|error| explain(kind, &error))?;
    match response.response {
        ControlResponse::Ok { data } => Ok(data),
        ControlResponse::Error { error } => Err(explain(kind, &error)),
    }
}

/// The error with what to do about it.
fn explain(kind: ActionKind, error: &ControlError) -> String {
    let hint = match error.code {
        ErrorCode::InvalidParams | ErrorCode::InvalidRequest => {
            match kind.metadata().parameter_spec {
                // These errors are about the project or the environment, in full.
                ActionParameterSpec::EnvironmentRun => String::new(),
                ActionParameterSpec::None => "Esta ação não recebe params.".to_owned(),
                spec => format!("Formato de params: {}", params_example(spec)),
            }
        }
        ErrorCode::InvalidSelector
        | ErrorCode::AmbiguousTarget
        | ErrorCode::StaleTarget
        | ErrorCode::MissingTarget => TARGET_FORMAT.to_owned(),
        ErrorCode::LocalControlDisabled
        | ErrorCode::UnauthorizedLocalClient
        | ErrorCode::InsufficientPermissions
        | ErrorCode::NotAllowlisted => {
            "Peça ao usuário para conferir Configurações > Scripting no Kikito.".to_owned()
        }
        ErrorCode::NoInstance
        | ErrorCode::AmbiguousInstance
        | ErrorCode::TransportUnavailable
        | ErrorCode::BridgeUnavailable => {
            "O Kikito pode ter fechado ou estar ocupado. Confira com kikito_status e tente de novo."
                .to_owned()
        }
        ErrorCode::ProtocolVersionUnsupported | ErrorCode::UnsupportedAction => {
            "Esta versão do Kikito não atende ao pedido. Veja as ações em kikito_actions."
                .to_owned()
        }
        ErrorCode::TargetStateConflict | ErrorCode::Internal => String::new(),
    };
    let details = error
        .details
        .as_deref()
        .map(|details| format!(" ({details})"))
        .unwrap_or_default();
    format!("{}{details}\n{hint}", error.message)
        .trim_end()
        .to_owned()
}

/// Example `params` for each parameter contract, so agents can call an action without guessing.
fn params_example(spec: ActionParameterSpec) -> Value {
    match spec {
        ActionParameterSpec::None => json!({}),
        ActionParameterSpec::ActionName => json!({ "action": "tab.list" }),
        ActionParameterSpec::BindingName => json!({ "binding_name": "..." }),
        ActionParameterSpec::BooleanValue => json!({ "value": true }),
        ActionParameterSpec::ColorValue => json!({ "color": "#3b82f6" }),
        ActionParameterSpec::Direction => {
            json!({ "direction": "left|right|up|down|previous|next" })
        }
        ActionParameterSpec::BrowserOpen => json!({
            "query": "opcional: URL ou busca",
            "terminal_session": "opcional: UUID da sessão de terminal (WARP_TERMINAL_SESSION_UUID)",
            "background": "opcional: true abre sem mostrar",
            "request": "opcional: UUID seu, para pedir a página depois"
        }),
        ActionParameterSpec::BrowserSelect => json!({
            "target_id": "id de browser_status",
            "background": "opcional: true mantém a página ativa sem mostrar"
        }),
        ActionParameterSpec::EnvironmentRun => json!({
            "operation": "status|start|stop|logs|restart",
            "project": "C:/pasta/do/projeto",
            "name": "nome do ambiente (opcional em status)",
            "service": "serviço, em logs e restart",
            "tail": 100
        }),
        ActionParameterSpec::FileOpen => {
            json!({ "path": "C:/caminho/arquivo.rs", "line": 1, "column": 1, "new_tab": false })
        }
        ActionParameterSpec::Key => json!({ "key": "..." }),
        ActionParameterSpec::KeyValue => json!({ "key": "...", "value": "..." }),
        ActionParameterSpec::Namespace => json!({ "namespace": "opcional" }),
        ActionParameterSpec::PanelOpen => {
            json!({ "panel": "git|containers|designs|ambientes|api|pull_requests|conversas|copias" })
        }
        ActionParameterSpec::PageQuery => json!({ "page": "opcional", "query": "opcional" }),
        ActionParameterSpec::Query => json!({ "query": "opcional" }),
        ActionParameterSpec::Rename => json!({ "title": "..." }),
        ActionParameterSpec::Resize => json!({ "direction": "left|right|up|down", "amount": 10 }),
        ActionParameterSpec::TabActivate => json!({ "mode": "target|previous|next|last" }),
        ActionParameterSpec::TabClose => json!({ "mode": "target|active|others|right_of" }),
        ActionParameterSpec::TabCreate => {
            json!({ "tab_type": "terminal|agent|cloud_agent|default (opcional)" })
        }
        ActionParameterSpec::Text => json!({ "text": "..." }),
        ActionParameterSpec::ThemeName => json!({ "theme_name": "..." }),
    }
}

fn pretty(value: &Value) -> ToolResult {
    serde_json::to_string_pretty(value).map_err(|err| err.to_string())
}

#[cfg(test)]
#[path = "kikito_tests.rs"]
mod tests;
