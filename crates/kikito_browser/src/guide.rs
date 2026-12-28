//! `kikito_guia`: usage guides agents read on demand, one per area.

use serde_json::{Value, json};

use crate::tools::{ToolResult, string_arg};

const DEFAULT_TOPIC: &str = "inicio";

/// `(topic, text)`, in the order they are offered.
const TOPICS: &[(&str, &str)] = &[
    (DEFAULT_TOPIC, include_str!("guides/inicio.md")),
    ("navegador", include_str!("guides/navegador.md")),
    ("ambientes", include_str!("guides/ambientes.md")),
    ("api", include_str!("guides/api.md")),
    ("banco", include_str!("guides/banco.md")),
    ("pull_requests", include_str!("guides/pull_requests.md")),
    ("docker", include_str!("guides/docker.md")),
    ("designs", include_str!("guides/designs.md")),
    ("kikito", include_str!("guides/kikito.md")),
];

pub(crate) fn schema() -> Value {
    let topics: Vec<&str> = TOPICS.iter().map(|(topic, _)| *topic).collect();
    json!({
        "type": "object",
        "properties": {
            "topico": {
                "type": "string",
                "enum": topics,
                "default": DEFAULT_TOPIC,
                "description": "Área do guia. Sem ele, o índice com o que cada área resolve.",
            },
        },
    })
}

pub(crate) fn read(arguments: &Value) -> ToolResult {
    let wanted = string_arg(arguments, "topico").unwrap_or(DEFAULT_TOPIC);
    TOPICS
        .iter()
        .find(|(topic, _)| *topic == wanted)
        .map(|(_, text)| (*text).to_owned())
        .ok_or_else(|| format!("tópico desconhecido: {wanted}. Chame kikito_guia sem parâmetros."))
}

#[cfg(test)]
#[path = "guide_tests.rs"]
mod tests;
