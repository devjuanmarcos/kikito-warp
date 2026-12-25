use std::path::Path;

use super::*;
use crate::api::is_contained;

/// Every rule an agent relies on to call a tool right the first time.
fn check_schema(place: &str, schema: &Value) {
    let empty = serde_json::Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    for required in schema["required"].as_array().into_iter().flatten() {
        let name = required.as_str().unwrap();
        assert!(properties.contains_key(name), "{place}: {name} não existe");
    }
    for (name, property) in properties {
        check_value(&format!("{place}.{name}"), property);
    }
}

fn check_value(place: &str, value: &Value) {
    let kind = value["type"].as_str().unwrap_or_default();
    assert!(
        ["string", "integer", "number", "boolean", "array", "object"].contains(&kind),
        "{place}: tipo inválido"
    );
    assert!(
        value["description"]
            .as_str()
            .is_some_and(|text| text.len() > 5),
        "{place}: sem descrição"
    );
    if let Some(options) = value["enum"].as_array() {
        let unique: std::collections::HashSet<_> = options.iter().map(Value::to_string).collect();
        assert_eq!(unique.len(), options.len(), "{place}: enum repetido");
    }
    if kind == "array" {
        let items = &value["items"];
        assert!(items["type"].is_string(), "{place}: itens sem tipo");
        check_schema(&format!("{place}[]"), items);
    }
    check_schema(place, value);
}

#[test]
fn every_tool_is_described_and_has_a_precise_schema() {
    let mut names = std::collections::HashSet::new();
    for definition in definitions() {
        let name = definition["name"].as_str().unwrap();
        assert!(names.insert(name.to_owned()), "{name} repetida");
        let description = definition["description"].as_str().unwrap();
        assert!(description.chars().count() >= 40, "{name}: descrição curta");
        assert!(!description.contains("  "), "{name}: espaços repetidos");
        let schema = &definition["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
        check_schema(name, schema);
        assert!(
            definition["annotations"]["readOnlyHint"].is_boolean(),
            "{name}"
        );
    }
}

/// The example in each description has to be accepted by the tool's own schema.
#[test]
fn examples_in_descriptions_are_valid_calls() {
    for tool in TOOLS {
        let Some((_, example)) = tool.description.split_once("Exemplo") else {
            continue;
        };
        let start = example.find('{').unwrap();
        let mut stream = serde_json::Deserializer::from_str(&example[start..]).into_iter::<Value>();
        let arguments = stream.next().unwrap().unwrap();
        arguments::check(&schema(tool), &arguments)
            .unwrap_or_else(|error| panic!("{}: {error}", tool.name));
    }
}

#[test]
fn hints_name_existing_tools() {
    for name in READ_ONLY.iter().chain(DESTRUCTIVE) {
        assert!(TOOLS.iter().any(|tool| tool.name == *name), "{name}");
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

#[test]
fn calls_need_the_pages_they_name() {
    let pages = |needs: &Needs| needs.pages.iter().cloned().collect::<Vec<_>>();
    assert!(needs("browser_open", &json!({ "url": "a" })).opens);
    assert!(needs("browser_read", &json!({})).follows);
    let named = needs("browser_read", &json!({ "target_id": "a" }));
    assert!(!named.follows);
    assert_eq!(pages(&named), ["a"]);
    assert_eq!(needs("browser_status", &json!({})), Needs::default());
    assert!(needs("browser_close", &json!({ "all": true })).everything);
    assert!(needs("docker_ps", &json!({})).other_tools);

    let batch = needs(
        "browser_batch",
        &json!({ "target_id": "a", "steps": [
            { "tool": "browser_read" },
            { "tool": "browser_click", "arguments": { "target_id": "b", "ref": 1 } },
        ]}),
    );
    assert!(!batch.follows);
    assert_eq!(pages(&batch), ["a", "b"]);
    // Many addresses open pages of their own.
    let many = needs(
        "browser_batch",
        &json!({ "urls": ["a"], "steps": [{ "tool": "browser_eval" }] }),
    );
    assert_eq!(many, Needs::default());
    // What comes after an open goes to the page it opened.
    let opening = needs(
        "browser_batch",
        &json!({ "steps": [
            { "tool": "browser_open", "arguments": { "url": "a" } },
            { "tool": "browser_read" },
        ]}),
    );
    assert!(opening.opens && !opening.follows);
}

#[test]
fn a_batch_checks_every_name_before_running() {
    for tool in ["docker_exec", "browser_batch", "nao_existe"] {
        let steps =
            serde_json::json!({ "steps": [{ "tool": "browser_status" }, { "tool": tool }] });
        let error = batch(&steps).unwrap_err();
        assert!(error.starts_with("passo 2"), "{error}");
    }
    assert!(batch(&serde_json::json!({ "steps": [] })).is_err());
}
