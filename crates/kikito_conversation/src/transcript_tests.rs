use std::fs::OpenOptions;
use std::io::Write;

use serde_json::json;
use tempfile::TempDir;

use super::*;
use crate::steps::StepState;

struct Fixture {
    _folder: TempDir,
    transcript: Transcript,
}

impl Fixture {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let transcript = Transcript::new(folder.path().join("s.jsonl"));
        Self {
            _folder: folder,
            transcript,
        }
    }

    fn raw(&self, text: &str) {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.transcript.path())
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }

    fn write(&mut self, records: &[Value]) -> Vec<Item> {
        for record in records {
            self.raw(&format!("{record}\n"));
        }
        self.transcript.follow().unwrap();
        self.transcript.items().cloned().collect()
    }
}

fn person(text: &str) -> Value {
    json!({"type": "user", "origin": {"kind": "human"}, "message": {"content": text}})
}

fn claude(blocks: Value) -> Value {
    json!({"type": "assistant", "message": {
        "model": "claude-opus-5-6",
        "usage": {"input_tokens": 2, "cache_creation_input_tokens": 100, "cache_read_input_tokens": 900},
        "content": blocks,
    }})
}

fn user(text: &str) -> Item {
    Item::User {
        text: text.to_owned(),
        images: 0,
    }
}

#[test]
fn a_turn_becomes_message_steps_and_answer() {
    let mut fixture = Fixture::new();
    let items = fixture.write(&[
        person("Arruma o botão"),
        claude(json!([{"type": "thinking", "thinking": ""}])),
        claude(json!([{"type": "tool_use", "id": "1", "name": "Read", "input": {"file_path": "a.ts"}}])),
        claude(json!([{"type": "tool_use", "id": "2", "name": "Bash", "input": {"command": "pnpm test"}}])),
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "1"}]}}),
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "2", "is_error": true}]}}),
        claude(json!([{"type": "text", "text": "Pronto."}])),
    ]);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0], user("Arruma o botão"));
    let Item::Steps(steps) = &items[1] else {
        panic!("esperava os passos");
    };
    assert_eq!(steps[0].state, StepState::Done);
    assert_eq!(steps[1].state, StepState::Failed);
    assert_eq!(
        items[2],
        Item::Claude {
            text: "Pronto.".to_owned()
        }
    );
    assert_eq!(fixture.transcript.model(), Some("claude-opus-5-6"));
    assert_eq!(fixture.transcript.context_tokens(), Some(1002));
}

#[test]
fn leaves_out_what_the_person_did_not_type() {
    let mut fixture = Fixture::new();
    let items = fixture.write(&[
        json!({"type": "user", "isMeta": true, "message": {"content": "nota interna"}}),
        json!({"type": "user", "origin": {"kind": "task-notification"}, "message": {"content": "tarefa"}}),
        json!({"type": "user", "isSidechain": true, "message": {"content": "do agente"}}),
        person("<system-reminder>\noi\n</system-reminder>\n\n<local-command-stdout></local-command-stdout>"),
        person("<artifact-view-context artifact=\"x\">{}</artifact-view-context>\n\npode"),
        person("<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>opus</command-args>"),
        person("<div> no meu HTML quebrou"),
    ]);
    assert_eq!(
        items,
        [
            user("pode"),
            user("/model opus"),
            user("<div> no meu HTML quebrou")
        ]
    );
}

#[test]
fn a_half_written_line_waits_for_its_end() {
    let mut fixture = Fixture::new();
    let line = person("inteira").to_string();
    let (start, end) = line.split_at(20);
    fixture.raw(start);
    assert!(!fixture.transcript.follow().unwrap());
    fixture.raw(&format!("{end}\n"));
    assert!(fixture.transcript.follow().unwrap());
    assert!(!fixture.transcript.follow().unwrap());
    assert_eq!(fixture.transcript.items().len(), 1);
}

#[test]
fn a_long_transcript_shows_only_its_end() {
    let mut fixture = Fixture::new();
    let filler = format!("{}\n", person(&"x".repeat(1024 * 1024)));
    for _ in 0..5 {
        fixture.raw(&filler);
    }
    let items = fixture.write(&[person("última")]);
    assert!(fixture.transcript.is_shortened());
    assert_eq!(items.last(), Some(&user("última")));
    assert!(items.len() < 6);
}

#[test]
fn steps_still_finish_after_old_items_are_dropped() {
    let mut fixture = Fixture::new();
    let mut records: Vec<_> = (0..MAXIMUM_ITEMS + 10).map(|_| person("oi")).collect();
    records.push(claude(
        json!([{"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": "x"}}]),
    ));
    fixture.write(&records);
    assert_eq!(fixture.transcript.first_position(), 11);
    let items = fixture.write(&[
        json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "1"}]}}),
    ]);
    let Some(Item::Steps(steps)) = items.last() else {
        panic!("esperava os passos");
    };
    assert_eq!(steps[0].state, StepState::Done);
}

#[test]
fn follows_the_queue_interruptions_and_compaction() {
    let mut fixture = Fixture::new();
    let items = fixture.write(&[
        json!({"type": "queue-operation", "operation": "enqueue", "content": "primeira"}),
        json!({"type": "queue-operation", "operation": "enqueue", "content": "segunda"}),
        json!({"type": "queue-operation", "operation": "dequeue"}),
        json!({"type": "user", "message": {"content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
        json!({"type": "user", "isCompactSummary": true, "message": {"content": "resumo longo"}}),
        json!({"type": "assistant", "isApiErrorMessage": true, "message": {"model": "<synthetic>", "content": [{"type": "text", "text": "Limite"}]}}),
    ]);
    assert_eq!(fixture.transcript.queued().collect::<Vec<_>>(), ["segunda"]);
    assert_eq!(
        items,
        [
            Item::Interrupted,
            Item::Compacted,
            Item::Failure {
                text: "Limite".to_owned()
            }
        ]
    );
    assert_eq!(fixture.transcript.model(), None);
}

#[test]
fn an_unknown_format_is_reported_and_a_new_session_is_not() {
    let mut fixture = Fixture::new();
    assert!(!fixture.transcript.is_unrecognized());
    fixture.write(&vec![json!({"kind": "novo"}); 6]);
    assert!(fixture.transcript.is_unrecognized());
}

#[test]
fn a_rewritten_file_starts_over() {
    let mut fixture = Fixture::new();
    fixture.write(&[person("uma"), person("duas")]);
    std::fs::write(fixture.transcript.path(), format!("{}\n", person("nova"))).unwrap();
    assert_eq!(fixture.write(&[]), [user("nova")]);
}

#[test]
fn knows_the_effort_and_the_branch() {
    let mut fixture = Fixture::new();
    let mut answer = claude(json!([{"type": "text", "text": "Oi"}]));
    answer["effort"] = json!("medium");
    answer["gitBranch"] = json!("main");
    fixture.write(&[answer]);
    assert_eq!(fixture.transcript.effort(), Some("medium"));
    assert_eq!(fixture.transcript.branch(), Some("main"));

    let mut command =
        person("<command-name>/effort</command-name>\n<command-args>high</command-args>");
    command["gitBranch"] = json!("HEAD");
    fixture.write(&[command]);
    assert_eq!(fixture.transcript.effort(), Some("high"));
    assert_eq!(fixture.transcript.branch(), None);

    fixture.write(&[person("/effort qualquer")]);
    assert_eq!(fixture.transcript.effort(), Some("high"));
}

#[test]
fn shows_short_model_names() {
    assert_eq!(model_name("claude-opus-5-6"), "Opus 5.6");
    assert_eq!(model_name("claude-haiku-4-5-20251001"), "Haiku 4.5");
    assert_eq!(model_name("claude-sonnet-5-6[1m]"), "Sonnet 5.6");
}

fn linked(mut record: Value, id: &str, parent: &str) -> Value {
    record["uuid"] = json!(id);
    record["parentUuid"] = json!(parent);
    record
}

#[test]
fn a_rewind_leaves_the_abandoned_branch_out() {
    let mut fixture = Fixture::new();
    let answer = |text: &str| claude(json!([{"type": "text", "text": text}]));
    fixture.write(&[
        linked(person("primeira"), "a", ""),
        linked(answer("resposta"), "b", "a"),
        linked(person("errada"), "c", "b"),
        linked(answer("abandonada"), "d", "c"),
    ]);
    let items = fixture.write(&[linked(person("certa"), "e", "b")]);
    let expected = [
        user("primeira"),
        Item::Claude {
            text: "resposta".to_owned(),
        },
        user("certa"),
    ];
    assert_eq!(items, expected);
    assert_eq!(fixture.transcript.answer_id(1), Some("b"));
    assert_eq!(fixture.transcript.answer_id(3), None);
}

#[test]
fn a_message_that_continues_the_conversation_keeps_it() {
    let mut fixture = Fixture::new();
    let items = fixture.write(&[
        linked(person("primeira"), "a", ""),
        linked(json!({"type": "attachment"}), "b", "a"),
        linked(person("segunda"), "c", "b"),
        linked(person("de um registro desconhecido"), "d", "z"),
    ]);
    assert_eq!(items.len(), 3);
}
