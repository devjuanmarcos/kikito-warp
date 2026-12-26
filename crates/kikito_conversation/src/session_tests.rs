use std::fs;

use super::*;

fn record(pid: u32, id: &str, status: &str, updated_at: u64) -> Record {
    Record {
        pid,
        session_id: id.to_owned(),
        cwd: None,
        status: status.to_owned(),
        updated_at,
    }
}

#[test]
fn only_processes_below_the_shell_belong_to_it() {
    let parent = |pid| match pid {
        30 => Some(20),
        20 => Some(10),
        31 => Some(11),
        _ => None,
    };
    assert!(descends_from(30, 10, &parent));
    assert!(!descends_from(31, 10, &parent));
}

fn write_session(claude: &Path, pid: u32, text: &str) {
    let sessions = claude.join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    fs::write(sessions.join(format!("{pid}.json")), text).unwrap();
}

#[test]
fn each_process_is_looked_up_in_its_own_folder() {
    let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_session(
        one.path(),
        5,
        r#"{"pid":5,"sessionId":"velha","updatedAt":1}"#,
    );
    write_session(
        one.path(),
        6,
        r#"{"pid":6,"sessionId":"sobra","updatedAt":9}"#,
    );
    write_session(
        other.path(),
        6,
        r#"{"pid":6,"sessionId":"nova","cwd":"/projetos/loja","updatedAt":2}"#,
    );
    let processes = [(5, one.path().to_owned()), (6, other.path().to_owned())];
    let session = newest_session(processes.into_iter()).unwrap();
    assert_eq!(
        (session.id.as_str(), session.claude.as_path()),
        ("nova", other.path())
    );
    assert_eq!(session.folder.as_deref(), Some(Path::new("/projetos/loja")));
}

#[test]
fn the_folder_comes_from_the_environment_of_the_process() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_str().unwrap();
    let environment = |name: &str, value: &str| {
        vec![
            OsString::from("PATH=x"),
            OsString::from(format!("{name}={value}")),
        ]
    };
    let found = config_folder(&environment("CLAUDE_CONFIG_DIR", path));
    assert_eq!(found.as_deref(), Some(folder.path()));
    assert_eq!(config_folder(&environment("OUTRA", path)), None);
    assert_eq!(config_folder(&environment("CLAUDE_CONFIG_DIR", "")), None);
}

#[cfg(any(windows, target_os = "linux"))]
#[allow(clippy::disallowed_types)]
#[test]
fn finds_a_running_claude_of_another_account() {
    let (default, account) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        command
    } else {
        let mut command = std::process::Command::new("sleep");
        command.arg("60");
        command
    };
    let mut child = command
        .env(CONFIG_DIR, account.path())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    write_session(
        account.path(),
        child.id(),
        &format!(r#"{{"pid":{},"sessionId":"outra-conta"}}"#, child.id()),
    );
    let session = session_for_shell(default.path(), std::process::id());
    child.kill().unwrap();
    child.wait().unwrap();
    let session = session.unwrap();
    assert_eq!(session.id, "outra-conta");
    assert_eq!(session.claude, account.path());
}

#[test]
fn a_loop_in_the_process_tree_ends() {
    let parent = |pid| Some(if pid == 1 { 2 } else { 1 });
    assert!(!descends_from(1, 9, &parent));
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
    let session = newest_session(
        [7, 8]
            .map(|pid| (pid, folder.path().to_owned()))
            .into_iter(),
    )
    .unwrap();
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
