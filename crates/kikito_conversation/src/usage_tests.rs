use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::pricing::cost;
use super::{History, Row, Tokens, total, totals_by};

const MODEL: &str = "claude-opus-5-6";

struct Folder {
    root: TempDir,
}

impl Folder {
    fn new() -> Self {
        Self {
            root: TempDir::new().unwrap(),
        }
    }

    fn claude(&self) -> PathBuf {
        self.root.path().join("claude")
    }

    fn copy(&self) -> PathBuf {
        self.root.path().join("uso")
    }

    fn transcript(&self, name: &str) -> PathBuf {
        self.claude().join("projects").join(name)
    }

    fn write(&self, name: &str, lines: &[Value]) {
        let path = self.transcript(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut history = History::load(self.copy());
        history.refresh(&self.claude()).unwrap();
        history.rows(&self.claude())
    }
}

fn answer(id: &str, folder: &str, output: u64) -> Value {
    json!({
        "type": "assistant",
        "timestamp": "2026-12-20T15:00:00.000Z",
        "sessionId": "s",
        "requestId": format!("req-{id}"),
        "cwd": folder,
        "message": {
            "id": id,
            "model": MODEL,
            "usage": {
                "input_tokens": 10,
                "output_tokens": output,
                "cache_creation_input_tokens": 100,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 40,
                    "ephemeral_1h_input_tokens": 60
                },
                "cache_read_input_tokens": 1000
            }
        }
    })
}

// `type` comes first in the lines that Claude Code writes.
fn title(text: &str) -> String {
    format!(r#"{{"type":"custom-title","customTitle":"{text}","sessionId":"s"}}"#)
}

#[test]
fn blocks_of_one_answer_count_once() {
    let folder = Folder::new();
    folder.write(
        "-p/a.jsonl",
        &[
            answer("1", "/p", 5),
            answer("1", "/p", 50),
            answer("2", "/p", 7),
        ],
    );

    let total = total(&folder.rows());

    assert_eq!(total.requests, 2);
    assert_eq!(
        total.tokens,
        Tokens {
            input: 20,
            output: 57,
            cache_write_5m: 80,
            cache_write_1h: 120,
            cache_read: 2000,
            web_searches: 0,
        }
    );
}

#[test]
fn a_branched_conversation_only_adds_what_is_new() {
    let folder = Folder::new();
    folder.write("-p/original.jsonl", &[answer("1", "/p", 5)]);
    let branch = folder.transcript("-p/branch.jsonl");
    fs::write(
        &branch,
        format!(
            "{}\n{}\n{}\n",
            r#"{"type":"derived-from","sessions":[{"id":"a","via":"fork"}]}"#,
            answer("1", "/p", 5),
            answer("2", "/p", 9)
        ),
    )
    .unwrap();

    let rows = folder.rows();
    let by_session = totals_by(&rows, |row| row.session.as_str());

    assert_eq!(by_session["original"].tokens.output, 5);
    assert_eq!(by_session["branch"].tokens.output, 9);
}

#[test]
fn agents_count_for_their_conversation_and_folder() {
    let folder = Folder::new();
    folder.write(
        "-p/a.jsonl",
        &[answer("1", "/p/inside", 1), answer("2", "/p", 1)],
    );
    folder.write(
        "-p/a/subagents/agent-x.jsonl",
        &[answer("3", "/p/elsewhere", 1)],
    );

    let rows = folder.rows();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].requests, 3);
    assert_eq!(rows[0].session, "a");
    assert_eq!(rows[0].folder, Path::new("/p"));
}

#[test]
fn new_lines_are_added_and_a_deleted_transcript_is_remembered() {
    let folder = Folder::new();
    folder.write("-p/a.jsonl", &[answer("1", "/p", 1)]);
    assert_eq!(total(&folder.rows()).requests, 1);

    folder.write("-p/a.jsonl", &[answer("2", "/p", 1)]);
    assert_eq!(total(&folder.rows()).requests, 2);

    fs::remove_file(folder.transcript("-p/a.jsonl")).unwrap();
    assert_eq!(total(&folder.rows()).requests, 2);
}

#[test]
fn an_unfinished_line_waits_for_its_end() {
    let folder = Folder::new();
    folder.write("-p/a.jsonl", &[answer("1", "/p", 1)]);
    let line = answer("2", "/p", 1).to_string();
    let (start, end) = line.split_at(line.len() / 2);
    let append = |text: &str| {
        fs::OpenOptions::new()
            .append(true)
            .open(folder.transcript("-p/a.jsonl"))
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    };

    append(start);
    assert_eq!(total(&folder.rows()).requests, 1);
    append(end);
    append("\n");
    assert_eq!(total(&folder.rows()).requests, 2);
}

#[test]
fn a_transcript_written_again_replaces_the_old_one() {
    let folder = Folder::new();
    folder.write("-p/a.jsonl", &[answer("1", "/p", 1), answer("2", "/p", 1)]);
    folder.rows();

    fs::remove_file(folder.transcript("-p/a.jsonl")).unwrap();
    folder.write(
        "-p/a.jsonl",
        &[json!({"a": "outro começo"}), answer("3", "/p", 1)],
    );

    assert_eq!(total(&folder.rows()).requests, 1);
}

#[test]
fn the_last_title_names_the_conversation() {
    let folder = Folder::new();
    folder.write("-p/a.jsonl", &[answer("1", "/p", 1)]);
    let mut text = fs::read_to_string(folder.transcript("-p/a.jsonl")).unwrap();
    text += &format!("{}\n{}\n", title("Antigo"), title("Correção do menu"));
    fs::write(folder.transcript("-p/a.jsonl"), text).unwrap();

    assert_eq!(folder.rows()[0].title.as_deref(), Some("Correção do menu"));
}

#[test]
fn messages_written_by_claude_code_are_not_usage() {
    let folder = Folder::new();
    let mut local = answer("1", "/p", 0);
    local["message"]["model"] = json!("<synthetic>");
    folder.write("-p/a.jsonl", &[local]);

    assert!(folder.rows().is_empty());
}

#[test]
fn no_conversations_is_not_an_error() {
    assert!(Folder::new().rows().is_empty());
}

#[test]
fn an_unknown_model_has_no_price() {
    let folder = Folder::new();
    let mut other = answer("2", "/p", 1);
    other["message"]["model"] = json!("claude-novo-9");
    folder.write("-p/a.jsonl", &[answer("1", "/p", 1), other]);

    let total = total(&folder.rows());

    assert_eq!(total.requests, 2);
    assert_eq!(total.unpriced, 1);
    assert!(total.cost > 0.);
}

#[track_caller]
fn assert_cost(model: &str, tokens: Tokens, fast: bool, expected: f64) {
    let cost = cost(model, &tokens, fast, false).unwrap();
    assert!((cost - expected).abs() < 1e-9, "{cost} != {expected}");
}

#[test]
fn prices_follow_the_official_table() {
    let million = Tokens {
        input: 1_000_000,
        output: 1_000_000,
        cache_write_5m: 1_000_000,
        cache_write_1h: 1_000_000,
        cache_read: 1_000_000,
        web_searches: 0,
    };
    assert_cost(MODEL, million, false, 4. + 20. + 5. + 8. + 0.2);
    assert_cost(MODEL, million, true, 2. * (4. + 20. + 5. + 8. + 0.2));
    assert_cost(
        "claude-opus-4-5-20251101",
        million,
        false,
        5. + 25. + 6.25 + 10. + 0.5,
    );
    assert_cost(
        "claude-sonnet-5-5[1m]",
        million,
        false,
        2. + 10. + 2.5 + 4. + 0.1,
    );
}

#[test]
fn haiku_charges_more_for_long_prompts() {
    let prompt = |cache_read| Tokens {
        output: 1_000_000,
        cache_read,
        ..Tokens::default()
    };
    assert_cost("claude-haiku-5-5", prompt(100_000), false, 0.5 + 0.001);
    assert_cost(
        "claude-haiku-5-5",
        prompt(100_001),
        false,
        2.5 + 0.005_000_05,
    );
}
