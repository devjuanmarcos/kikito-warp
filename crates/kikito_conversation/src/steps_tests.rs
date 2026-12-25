use serde_json::json;

use super::*;

#[test]
fn describes_each_tool_by_what_it_touches() {
    let read = Step::from_call("Read", &json!({"file_path": "src/a.rs"}));
    assert_eq!(
        (read.kind, read.target.as_str()),
        (StepKind::Read, "src/a.rs")
    );
    let run = Step::from_call("Bash", &json!({"command": "\n  pnpm test\npnpm build"}));
    assert_eq!(
        (run.kind, run.target.as_str()),
        (StepKind::Run, "pnpm test")
    );
    let other = Step::from_call("mcp__kikito__browser_open", &json!({}));
    assert_eq!(other.target, "kikito · browser_open");
    let question = json!({"questions": [{"question": "Qual banco?"}]});
    assert_eq!(
        Step::from_call("AskUserQuestion", &question).target,
        "Qual banco?"
    );
}

#[test]
fn long_commands_are_cut_between_characters() {
    let step = Step::from_call("Bash", &json!({"command": "é".repeat(400)}));
    assert_eq!(step.target.chars().count(), MAXIMUM_TARGET + 1);
}

#[test]
fn counts_changed_lines_of_edits_and_new_files() {
    let mut edit = Step::from_call("Edit", &json!({"file_path": "a"}));
    edit.finish(
        false,
        &json!({"structuredPatch": [{"lines": [" a", "+b", "+c", "-d"]}]}),
    );
    assert_eq!(edit.change, Some((2, 1)));
    let mut write = Step::from_call("Write", &json!({"file_path": "a"}));
    write.finish(false, &json!({"structuredPatch": [], "content": "a\nb\n"}));
    assert_eq!(write.change, Some((2, 0)));
    let mut failed = Step::from_call("Edit", &json!({"file_path": "a"}));
    failed.finish(true, &json!("Error"));
    assert_eq!((failed.state, failed.change), (StepState::Failed, None));
}

#[test]
fn sums_up_steps_counting_each_file_once() {
    let call = |name, input| Step::from_call(name, &input);
    let steps = [
        call("Read", json!({"file_path": "a"})),
        call("Read", json!({"file_path": "a"})),
        call("Read", json!({"file_path": "b"})),
        call("Edit", json!({"file_path": "a"})),
        call("Bash", json!({"command": "x"})),
    ];
    assert_eq!(
        summary(&steps),
        "Leu 2 arquivos, editou 1 arquivo, rodou 1 comando"
    );
    assert_eq!(summary(&[]), "");
}
