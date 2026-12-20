use super::*;

fn matches(key: &str) -> bool {
    is_inherited_claude_code_session_var(OsStr::new(key))
}

#[test]
fn matches_claude_code_session_markers() {
    for key in [
        "CLAUDECODE",
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_MESSAGING_SOCKET",
        "CLAUDE_CODE_MESSAGING_TOKEN",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_HOST_SESSION_ID",
        "CLAUDE_PID",
        "CLAUDE_AGENT_SDK_VERSION",
        "CLAUDE_EFFORT",
        "CLAUDE_PREVIEW_CLASSIFIER_FLOOR",
    ] {
        assert!(matches(key), "{key} should be stripped");
    }
}

#[test]
fn matches_case_insensitively() {
    assert!(matches("ClaudeCode"));
    assert!(matches("claude_code_child_session"));
    assert!(matches("Claude_Agent_Sdk_Version"));
}

#[test]
fn keeps_user_configuration() {
    for key in [
        "CLAUDE_CONFIG_DIR",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_BASE_URL",
        "CLAUDE",
        "CLAUDE_CODE",
        "CLAUDE_CODE_",
        "CLAUDECODE_EXTRA",
        "MY_CLAUDE_CODE_SESSION_ID",
        "CLAUDE_PIDS",
        "PATH",
        "TERM_PROGRAM",
    ] {
        assert!(!matches(key), "{key} should be kept");
    }
}

#[test]
fn collects_only_matching_names() {
    let vars = [
        ("PATH", "/usr/bin"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CONFIG_DIR", "/home/me/.claude"),
        ("CLAUDE_CODE_CHILD_SESSION", "1"),
        ("ANTHROPIC_MODEL", "x"),
    ]
    .map(|(key, value)| (OsString::from(key), OsString::from(value)));

    assert_eq!(
        inherited_claude_code_session_var_names(vars),
        vec![
            OsString::from("CLAUDECODE"),
            OsString::from("CLAUDE_CODE_CHILD_SESSION"),
        ],
    );
}
