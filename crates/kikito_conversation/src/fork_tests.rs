use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::fork;

fn record(kind: &str, id: &str, content: Value) -> Value {
    json!({
        "type": kind,
        "uuid": id,
        "sessionId": "original",
        "cwd": "/loja",
        "message": { "content": content },
    })
}

fn answer(id: &str) -> Value {
    record("assistant", id, json!([{ "type": "text", "text": id }]))
}

fn call(id: &str) -> Value {
    record("assistant", id, json!([{ "type": "tool_use", "id": id }]))
}

fn result(id: &str, call: &str) -> Value {
    record(
        "user",
        id,
        json!([{ "type": "tool_result", "tool_use_id": call }]),
    )
}

fn write(records: &[Value]) -> (TempDir, PathBuf) {
    let claude = TempDir::new().unwrap();
    let file = claude.path().join("projects/-loja/original.jsonl");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let text: String = records.iter().map(|record| format!("{record}\n")).collect();
    fs::write(&file, text).unwrap();
    (claude, file)
}

fn ids(claude: &Path, session: &str) -> Vec<String> {
    let file = claude.join(format!("projects/-loja/{session}.jsonl"));
    fs::read_to_string(file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .inspect(|record| assert_eq!(record["sessionId"], session))
        .filter_map(|record| record["uuid"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn copies_up_to_the_end_of_the_answer() {
    let mut cost = json!({ "type": "cost-state", "sessionId": "original" });
    cost["totalCostUSD"] = json!(9);
    let (claude, file) = write(&[
        record("user", "p1", json!("oi")),
        answer("a1"),
        call("c1"),
        result("r1", "c1"),
        answer("a2"),
        cost,
        record("user", "p2", json!("outra")),
        answer("a3"),
    ]);
    let before = fs::read(&file).unwrap();
    let copy = fork(claude.path(), "original", "a1").unwrap();

    assert_eq!(copy.folder, PathBuf::from("/loja"));
    assert_eq!(
        ids(claude.path(), &copy.session),
        ["p1", "a1", "c1", "r1", "a2"]
    );
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn never_leaves_a_tool_without_its_result() {
    let (claude, file) = write(&[
        record("user", "p1", json!("oi")),
        answer("a1"),
        call("c1"),
        call("c2"),
        result("r1", "c1"),
    ]);
    let copy = fork(claude.path(), "original", "a1").unwrap();
    assert_eq!(ids(claude.path(), &copy.session), ["p1", "a1"]);

    let error = fork(claude.path(), "original", "c1").unwrap_err();
    assert!(error.to_string().contains("ainda está trabalhando"));
    let files = fs::read_dir(file.parent().unwrap()).unwrap().count();
    assert_eq!(files, 2, "a cópia que falhou não deixa arquivo");
}

#[test]
fn stops_before_the_conversation_is_summarized() {
    let mut boundary = record("system", "s1", Value::Null);
    boundary["subtype"] = json!("compact_boundary");
    let (claude, _) = write(&[
        record("user", "p1", json!("oi")),
        answer("a1"),
        boundary,
        answer("a2"),
    ]);
    let copy = fork(claude.path(), "original", "a1").unwrap();
    assert_eq!(ids(claude.path(), &copy.session), ["p1", "a1"]);
    let copy = fork(claude.path(), "original", "a2").unwrap();
    assert_eq!(ids(claude.path(), &copy.session), ["p1", "a1", "s1", "a2"]);
}

#[test]
fn an_interrupted_tool_does_not_block_later_answers() {
    let (claude, _) = write(&[
        call("c1"),
        record("user", "p1", json!("esquece")),
        answer("a1"),
    ]);
    let copy = fork(claude.path(), "original", "a1").unwrap();
    assert_eq!(ids(claude.path(), &copy.session), ["c1", "p1", "a1"]);
}

#[test]
fn an_unknown_answer_is_an_error() {
    let (claude, _) = write(&[answer("a1")]);
    assert!(fork(claude.path(), "original", "zz").is_err());
    assert!(fork(claude.path(), "../original", "a1").is_err());
}

#[test]
fn the_copy_says_where_it_came_from() {
    let (claude, file) = write(&[answer("a1")]);
    let title = r#"{"type":"custom-title","customTitle":"Loja","sessionId":"original"}"#;
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, format!("{title}\n{text}")).unwrap();
    let copy = fork(claude.path(), "original", "a1").unwrap();
    let text = fs::read_to_string(file.with_file_name(format!("{}.jsonl", copy.session))).unwrap();
    let first = text.lines().next().unwrap();

    assert!(crate::files::is_copy(first.as_bytes()));
    assert!(text.contains(r#"{"type":"custom-title","customTitle":"Loja (continuação)""#));
}
