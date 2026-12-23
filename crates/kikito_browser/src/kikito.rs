//! Tools that drive the running Kikito Terminal through its local control plane.

use local_control::catalog::ActionParameterSpec;
use local_control::client::send_request;
use local_control::discovery::list_instances;
use local_control::{Action, ActionKind, InstanceRecord, RequestEnvelope, TargetSelector};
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
                "description": "Parâmetros da ação (ex.: {\"text\": \"git status\"} para input.insert).",
            },
            "target": {
                "type": "object",
                "description": "Alvo opcional: {\"window\"|\"tab\"|\"pane\"|\"session\": \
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
            .ok_or_else(|| format!("instância {id} não encontrada")),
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
    let actions: Vec<Value> = instance
        .actions
        .iter()
        .map(|metadata| {
            json!({
                "name": metadata.name,
                "target": metadata.target_scope,
                "params": params_example(metadata.parameter_spec),
                "result": metadata.result_spec,
            })
        })
        .collect();
    pretty(&json!({ "actions": actions }))
}

pub(crate) fn action(arguments: &Value) -> ToolResult {
    let name = crate::tools::required_string(arguments, "action")?;
    let kind: ActionKind = serde_json::from_value(Value::String(name.to_owned()))
        .map_err(|_| format!("ação desconhecida: {name}. Veja kikito_actions."))?;
    let params = match arguments.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(params) => params.clone(),
    };
    let target = match arguments.get("target") {
        None | Some(Value::Null) => TargetSelector::default(),
        Some(target) => {
            serde_json::from_value(target.clone()).map_err(|err| format!("alvo inválido: {err}"))?
        }
    };
    let instance = select_instance(arguments)?;
    let mut request = RequestEnvelope::new(Action { kind, params });
    request.target = target;
    let response = send_request(&instance, &request)
        .map_err(|err| serde_json::to_string_pretty(&err).unwrap_or_else(|_| format!("{err:?}")))?;
    pretty(&serde_json::to_value(&response.response).unwrap_or(Value::Null))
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
            "terminal_session": "opcional: UUID da sessão de terminal (WARP_TERMINAL_SESSION_UUID)"
        }),
        ActionParameterSpec::EnvironmentRun => json!({
            "operation": "status|start|stop",
            "project": "C:/pasta/do/projeto",
            "name": "nome do ambiente (opcional em status)"
        }),
        ActionParameterSpec::FileOpen => {
            json!({ "path": "C:/caminho/arquivo.rs", "line": 1, "column": 1, "new_tab": false })
        }
        ActionParameterSpec::Key => json!({ "key": "..." }),
        ActionParameterSpec::KeyValue => json!({ "key": "...", "value": "..." }),
        ActionParameterSpec::Namespace => json!({ "namespace": "opcional" }),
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
