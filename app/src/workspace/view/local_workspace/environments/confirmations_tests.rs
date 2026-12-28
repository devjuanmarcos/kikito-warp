use super::*;

fn key(project: u64, name: &str) -> EnvironmentKey {
    EnvironmentKey {
        project,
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
fn a_refusal_is_remembered_until_the_next_request() {
    let mut confirmations = Confirmations::default();
    let dev = key(1, "Dev");
    confirmations.refuse(&dev);
    assert!(!confirmations.was_refused(&dev));
    confirmations.ask(&dev, environment("Dev"));
    confirmations.refuse(&dev);
    assert!(confirmations.was_refused(&dev));
    assert_eq!(confirmations.shown(&dev), None);
    confirmations.ask(&dev, environment("Dev"));
    assert!(!confirmations.was_refused(&dev));
}

#[test]
fn a_stopped_environment_says_what_the_state_hides() {
    assert_eq!(stopped_note(false, true, &[]), None);
    assert!(stopped_note(true, false, &[]).unwrap().contains("cancelou"));
    assert!(
        stopped_note(false, false, &[])
            .unwrap()
            .contains("ambientes_start")
    );
    assert!(
        stopped_note(false, true, &["Banco"])
            .unwrap()
            .contains("rodando: Banco")
    );
}
