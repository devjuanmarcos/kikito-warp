use serde_json::json;

use super::*;

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "container": { "type": "string", "description": "Nome ou id." },
            "tail": { "type": "integer" },
            "x": { "type": "number" },
            "all": { "type": "boolean" },
            "command": { "type": "array", "description": "Lista de palavras." },
            "operation": { "type": "string", "enum": ["start", "stop"] },
        },
        "required": ["container"],
    })
}

#[test]
fn numbers_and_booleans_sent_as_text_are_accepted() {
    let arguments = json!({ "container": "a", "tail": "7", "x": "1.5", "all": "true" });
    assert_eq!(
        check(&schema(), &arguments).unwrap(),
        json!({ "container": "a", "tail": 7, "x": 1.5, "all": true })
    );
    assert_eq!(
        check(&schema(), &json!({ "container": "a", "tail": 7.0 })).unwrap()["tail"],
        7
    );
}

#[test]
fn null_means_not_given() {
    let checked = check(&schema(), &json!({ "container": "a", "tail": null })).unwrap();
    assert_eq!(checked, json!({ "container": "a" }));
    assert!(check(&schema(), &json!({ "container": null })).is_err());
}

#[test]
fn problems_say_what_is_accepted() {
    let problem = |arguments| check(&schema(), &arguments).unwrap_err();
    let unknown = problem(json!({ "nome": "a" }));
    assert!(unknown.contains("desconhecido: nome"), "{unknown}");
    assert!(unknown.contains("container (obrigatório)"), "{unknown}");
    assert!(problem(json!({})).contains("ausente: container"));
    assert!(problem(Value::Null).contains("ausente: container"));
    let list = problem(json!({ "container": "a", "command": "echo oi" }));
    assert!(list.contains("uma lista"), "{list}");
    assert!(list.contains("Lista de palavras."), "{list}");
    let option = problem(json!({ "container": "a", "operation": "rm" }));
    assert!(option.contains("start, stop"), "{option}");
    assert!(problem(json!(["a"])).contains("objeto JSON"));
}
