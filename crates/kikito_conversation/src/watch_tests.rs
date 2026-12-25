use std::fs;
use std::path::Path;

use serde_json::json;

use super::*;

fn user(text: &str) -> Item {
    Item::User {
        text: text.to_owned(),
        images: 0,
    }
}

fn claude(text: &str) -> Item {
    Item::Claude {
        text: text.to_owned(),
    }
}

fn step(name: &str, input: serde_json::Value, state: StepState) -> Step {
    let mut step = Step::from_call(name, &input);
    step.state = state;
    step
}

fn situation(status: SessionStatus, items: &[Item]) -> Situation {
    observe(status, &items.iter().collect::<Vec<_>>()).situation
}

#[test]
fn a_finished_turn_carries_the_prompt_and_the_answer() {
    let items = [user("Corrija o teste"), claude("Pronto.")];
    assert_eq!(
        observe(SessionStatus::Idle, &items.iter().collect::<Vec<_>>()),
        Observation {
            situation: Situation::Finished {
                answer: Some("Pronto.".to_owned())
            },
            prompt: Some("Corrija o teste".to_owned()),
        }
    );
}

#[test]
fn an_error_and_an_interruption_are_not_a_finished_turn() {
    let failed = [
        user("Oi"),
        Item::Failure {
            text: "Limite atingido".to_owned(),
        },
    ];
    assert_eq!(
        situation(SessionStatus::Idle, &failed),
        Situation::Failed {
            message: "Limite atingido".to_owned()
        }
    );
    assert_eq!(
        situation(SessionStatus::Idle, &[user("Oi"), Item::Interrupted]),
        Situation::Interrupted
    );
}

#[test]
fn an_error_of_an_older_turn_is_ignored() {
    let items = [
        user("Oi"),
        Item::Failure {
            text: "Limite atingido".to_owned(),
        },
        user("Tente de novo"),
    ];
    assert_eq!(
        situation(SessionStatus::Idle, &items),
        Situation::Finished { answer: None }
    );
}

#[test]
fn a_permission_names_the_step_that_has_not_run() {
    let pending = step("Bash", json!({"command": "ls"}), StepState::Running);
    let steps = Item::Steps(vec![
        step("Read", json!({"file_path": "a.rs"}), StepState::Done),
        pending.clone(),
    ]);
    assert_eq!(
        situation(SessionStatus::Waiting, &[user("Liste"), steps]),
        Situation::Permission(pending)
    );
}

#[test]
fn a_question_is_told_apart_from_a_permission() {
    let steps = Item::Steps(vec![step(
        "AskUserQuestion",
        json!({"questions": [{"question": "Qual banco?"}]}),
        StepState::Running,
    )]);
    assert_eq!(
        situation(SessionStatus::Waiting, &[user("Crie"), steps]),
        Situation::Question("Qual banco?".to_owned())
    );
}

#[test]
fn a_dialog_without_a_step_still_waits() {
    assert_eq!(situation(SessionStatus::Waiting, &[]), Situation::Waiting);
}

fn write_status(folder: &Path, status: &str) {
    fs::write(
        folder.join("sessions").join("7.json"),
        json!({"pid": 7, "sessionId": "abc", "status": status}).to_string(),
    )
    .unwrap();
}

#[test]
fn only_a_session_seen_working_can_finish() {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("sessions")).unwrap();
    write_status(folder.path(), "idle");
    let mut watch = SessionWatch::new(folder.path().to_owned(), 1);
    watch.session = session_by_pid(folder.path(), 7);

    let mut read = |status| {
        write_status(folder.path(), status);
        watch.read().unwrap().situation
    };
    assert_eq!(read("idle"), Situation::Idle);
    assert_eq!(read("busy"), Situation::Working);
    assert_eq!(read("idle"), Situation::Finished { answer: None });
    assert_eq!(read("waiting"), Situation::Waiting);
}
