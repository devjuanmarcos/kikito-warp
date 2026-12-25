use std::fs;

use super::*;

fn record(pid: u32, id: &str, status: &str, updated_at: u64) -> Record {
    Record {
        pid,
        session_id: id.to_owned(),
        status: status.to_owned(),
        updated_at,
    }
}

#[test]
fn finds_the_session_below_the_shell_and_ignores_the_others() {
    let parent = |pid| match pid {
        30 => Some(20),
        20 => Some(10),
        31 => Some(11),
        _ => None,
    };
    let records = vec![
        record(30, "aqui", "busy", 1),
        record(31, "outra-aba", "idle", 9),
    ];
    let session = newest_descendant(records, 10, parent).unwrap();
    assert_eq!(session.id, "aqui");
    assert_eq!(session.status, SessionStatus::Working);
}

#[test]
fn a_loop_in_the_process_tree_ends() {
    let parent = |pid| Some(if pid == 1 { 2 } else { 1 });
    assert!(newest_descendant(vec![record(1, "a", "", 0)], 9, parent).is_none());
}

#[test]
fn reads_open_sessions_and_skips_broken_files() {
    let folder = tempfile::tempdir().unwrap();
    let sessions = folder.path().join("sessions");
    fs::create_dir(&sessions).unwrap();
    fs::write(
        sessions.join("7.json"),
        r#"{"pid":7,"sessionId":"abc","status":"waiting","novo":[1]}"#,
    )
    .unwrap();
    fs::write(sessions.join("8.json"), "{").unwrap();
    fs::write(sessions.join("7.key"), "x").unwrap();
    let session = newest_descendant(open_sessions(folder.path()), 7, |_| None).unwrap();
    assert_eq!(session_by_pid(folder.path(), 7).as_ref(), Some(&session));
    assert_eq!(session_by_pid(folder.path(), 8), None);
    assert_eq!(
        (session.id.as_str(), session.status),
        ("abc", SessionStatus::Waiting)
    );
}

#[test]
fn the_transcript_is_found_in_any_project_and_never_outside() {
    let folder = tempfile::tempdir().unwrap();
    let project = folder.path().join("projects").join("D--algo");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("abc-1.jsonl"), "").unwrap();
    fs::write(folder.path().join("fora.jsonl"), "").unwrap();
    assert_eq!(
        transcript_path(folder.path(), "abc-1"),
        Some(project.join("abc-1.jsonl"))
    );
    assert_eq!(transcript_path(folder.path(), "../../fora"), None);
    assert_eq!(transcript_path(folder.path(), ""), None);
}

#[test]
fn a_session_is_placed_in_its_shell_or_elsewhere() {
    let parent = |pid| (pid == 7).then_some(3);
    let shells = || vec![("a", 2), ("b", 3)];
    assert_eq!(
        place(&[record(7, "x", "", 0)], shells(), parent),
        OpenIn::Shell("b")
    );
    assert_eq!(
        place(&[record(9, "x", "", 0)], shells(), parent),
        OpenIn::Elsewhere
    );
    assert_eq!(place(&[], shells(), parent), OpenIn::Nowhere);
}

#[test]
fn a_session_id_never_becomes_an_option_or_another_command() {
    assert!(is_session_id("8a88cd6e-5f86-4e4a-8c34-46356445c4cb"));
    for text in ["", "--help", "a;b", "a b", "../a", "a\"b"] {
        assert!(!is_session_id(text), "{text}");
    }
}
