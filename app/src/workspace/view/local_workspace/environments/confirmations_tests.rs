use super::*;

fn key(project: u64, name: &str) -> EnvironmentKey {
    EnvironmentKey {
        place: project.into(),
        name: name.to_owned(),
    }
}

fn environment(name: &str) -> Environment {
    serde_json::from_value(serde_json::json!({ "nome": name, "servicos": [] })).unwrap()
}

#[test]
fn a_request_outlives_the_requests_of_other_environments() {
    let mut confirmations = Confirmations::default();
    confirmations.ask(&key(1, "Dev"), environment("Dev"));
    confirmations.ask(&key(2, "Dev"), environment("Outro"));
    assert!(confirmations.take(&key(2, "Dev")).is_some());
    assert_eq!(
        confirmations.shown(&key(1, "Dev")),
        Some(&environment("Dev"))
    );
}

#[test]
fn asking_again_keeps_the_commands_on_screen() {
    let mut confirmations = Confirmations::default();
    confirmations.ask(&key(1, "Dev"), environment("Dev"));
    confirmations.ask(&key(1, "Dev"), environment("Trocado"));
    assert_eq!(
        confirmations.shown(&key(1, "Dev")),
        Some(&environment("Dev"))
    );
}

#[test]
fn a_stopped_environment_names_the_containers_that_run() {
    assert_eq!(stopped_note(&[]), None);
    assert!(stopped_note(&["Banco"]).unwrap().contains("rodando: Banco"));
}
