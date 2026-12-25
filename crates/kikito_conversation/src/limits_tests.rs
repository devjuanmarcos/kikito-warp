use super::*;

const INPUT: &str = r#"{
    "session_id": "abc-1",
    "model": {"id": "claude-opus-5-6", "display_name": "Opus 5.6"},
    "context_window": {"used_percentage": 38},
    "rate_limits": {
        "five_hour": {"used_percentage": 42.4, "resets_at": 1798150000},
        "seven_day": {"used_percentage": 61}
    }
}"#;

#[test]
fn records_the_limits_of_each_session() {
    let folder = tempfile::tempdir().unwrap();
    let line = record_limits(folder.path(), INPUT).unwrap();
    assert_eq!(line, "Opus 5.6 · 5h 42% · semana 61% · contexto 38%");
    let limits = read_limits(folder.path(), "abc-1").unwrap();
    assert_eq!(limits.five_hour.unwrap().resets_at, Some(1798150000));
    assert_eq!(limits.seven_day.unwrap().resets_at, None);
    assert_eq!(read_limits(folder.path(), "outra"), None);
}

#[test]
fn accepts_a_session_without_limits_and_refuses_paths() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(
        record_limits(folder.path(), r#"{"session_id":"a"}"#).unwrap(),
        ""
    );
    assert!(record_limits(folder.path(), r#"{"session_id":"../a"}"#).is_err());
    assert!(record_limits(folder.path(), "nada").is_err());
}

#[test]
fn turns_the_status_line_on_and_off_keeping_the_rest() {
    let claude = tempfile::tempdir().unwrap();
    let path = claude.path().join("settings.json");
    fs::write(&path, r#"{"theme":"dark","zeta":1,"alfa":{"b":2}}"#).unwrap();
    enable_limits(
        claude.path(),
        Path::new(r"D:\Program Files\K\kikito-browser.exe"),
    )
    .unwrap();
    assert!(limits_enabled(claude.path()));
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        saved["statusLine"]["command"],
        r#""D:/Program Files/K/kikito-browser.exe" claude-status"#
    );
    assert_eq!(saved["alfa"]["b"], 2);
    disable_limits(claude.path()).unwrap();
    assert!(!limits_enabled(claude.path()));
    let saved: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved, json!({"theme": "dark", "zeta": 1, "alfa": {"b": 2}}));
}

#[test]
fn never_replaces_a_status_line_or_broken_settings() {
    let claude = tempfile::tempdir().unwrap();
    let path = claude.path().join("settings.json");
    for text in [
        r#"{"statusLine":{"type":"command","command":"meu.sh"}}"#,
        "{quebrado",
    ] {
        fs::write(&path, text).unwrap();
        assert!(enable_limits(claude.path(), Path::new("kikito-browser.exe")).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
    }
}
