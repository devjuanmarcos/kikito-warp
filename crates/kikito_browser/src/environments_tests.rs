use super::*;

fn arguments(project: &std::path::Path) -> Value {
    json!({
        "project": project,
        "environment": {
            "nome": "Completo",
            "servicos": [
                { "nome": "Banco", "tipo": "container", "comando": "docker compose up -d", "porta": 5432 },
                {
                    "nome": "API",
                    "comando": "npm run dev",
                    "porta": 3000,
                    "depois_de": ["Banco"],
                    "variaveis": { "PORT": "{porta}" },
                },
            ],
        },
    })
}

/// Keeps the tests away from the trust file of whoever runs them.
fn save_without_trust(arguments: &Value) -> ToolResult {
    save_and(arguments, |_, _| {})
}

#[test]
fn saving_remembers_what_the_agent_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let remembered = std::cell::RefCell::new(Vec::new());
    save_and(&arguments(folder.path()), |_, environment| {
        remembered.borrow_mut().push(environment.name.clone());
    })
    .unwrap();
    assert_eq!(remembered.into_inner(), ["Completo"]);
}

#[test]
fn saves_lists_and_replaces() {
    let folder = tempfile::tempdir().unwrap();
    let arguments = arguments(folder.path());
    assert!(
        save_without_trust(&arguments)
            .unwrap()
            .contains("\"replaced\": false")
    );
    assert!(
        save_without_trust(&arguments)
            .unwrap()
            .contains("\"replaced\": true")
    );
    let listed: Value = serde_json::from_str(&list(&arguments).unwrap()).unwrap();
    let environments = listed["environments"].as_array().unwrap();
    assert_eq!(environments.len(), 1);
    assert_eq!(environments[0]["trusted"], false);
    assert_eq!(environments[0]["problem"], Value::Null);
    assert_eq!(environments[0]["environment"]["servicos"][1]["nome"], "API");
}

#[test]
fn rejects_an_environment_that_cannot_start() {
    let folder = tempfile::tempdir().unwrap();
    let mut arguments = arguments(folder.path());
    arguments["environment"]["servicos"][1]["depois_de"] = json!(["Fila"]);
    assert!(
        save_without_trust(&arguments)
            .unwrap_err()
            .contains("ambiente inválido")
    );
    assert!(!project_file(folder.path()).exists());
}

#[test]
fn removing_needs_confirmation_and_an_existing_environment() {
    let folder = tempfile::tempdir().unwrap();
    let mut arguments = arguments(folder.path());
    save_without_trust(&arguments).unwrap();
    arguments["instance_id"] = json!("nenhuma");
    arguments["name"] = json!("Completo");
    assert!(remove(&arguments).unwrap_err().contains("confirm: true"));
    arguments["confirm"] = json!(true);
    arguments["name"] = json!("Outro");
    assert!(remove(&arguments).unwrap_err().contains("Completo"));
    arguments["name"] = json!("Completo");
    assert!(remove(&arguments).unwrap().contains("npm run dev"));
    let listed: Value = serde_json::from_str(&list(&arguments).unwrap()).unwrap();
    assert_eq!(listed["environments"], json!([]));
    assert!(remove(&arguments).unwrap_err().contains("ambientes_detect"));
}

#[test]
fn each_state_says_what_to_do_next() {
    assert!(
        next_step(&["esperando o usuário conferir os comandos no painel Ambientes"])
            .unwrap()
            .contains("ambientes_start inicia sem")
    );
    assert!(
        next_step(&["rodando", "precisa de atenção"])
            .unwrap()
            .contains("ambientes_logs")
    );
    assert!(next_step(&[STARTING]).unwrap().contains("wait_secs"));
    assert_eq!(next_step(&["rodando"]), None);
}

#[test]
fn starting_needs_a_name() {
    assert!(start(&json!({})).unwrap_err().contains("name"));
}
