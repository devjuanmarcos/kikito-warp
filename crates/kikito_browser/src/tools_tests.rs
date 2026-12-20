use std::path::Path;

use super::*;
use crate::api::is_contained;

#[test]
fn every_tool_has_an_object_schema() {
    for definition in definitions() {
        assert_eq!(definition["inputSchema"]["type"], "object", "{definition}");
    }
}

#[test]
fn truncation_keeps_the_tail() {
    let text = format!("{}fim", "a".repeat(MAX_OUTPUT_CHARS));
    let truncated = truncate_output(text);
    assert!(truncated.ends_with("fim"));
    assert!(truncated.starts_with("[… 3 caracteres omitidos]"));
}

#[test]
fn short_output_is_untouched() {
    assert_eq!(truncate_output("ok".to_owned()), "ok");
}

#[test]
fn api_paths_cannot_escape_the_api_folder() {
    assert!(is_contained(Path::new("colecao/pasta/req.yaml")));
    assert!(!is_contained(Path::new("../segredo.txt")));
    assert!(!is_contained(Path::new("a/../../b")));
    assert!(!is_contained(Path::new("/etc/passwd")));
}

#[test]
fn unknown_kikito_action_is_rejected_before_connecting() {
    let result = call(
        "kikito_action",
        &serde_json::json!({ "action": "nao.existe" }),
    )
    .unwrap();
    assert!(result.unwrap_err().contains("ação desconhecida"));
}
