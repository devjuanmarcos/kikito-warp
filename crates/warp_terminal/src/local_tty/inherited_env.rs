//! Environment variables that must not leak from Kikito's own process into the shells it spawns.

use std::ffi::{OsStr, OsString};

const CLAUDE_CODE_SESSION_VAR_NAMES: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_PREVIEW_CLASSIFIER_FLOOR",
];

const CLAUDE_CODE_SESSION_VAR_PREFIXES: &[&str] = &["CLAUDE_CODE_", "CLAUDE_AGENT_SDK_"];

/// Returns whether `key` names session state that Claude Code exports to its own child processes.
///
/// When Kikito is launched from inside a Claude Code session (e.g. by an installer), forwarding
/// these makes `claude` run in a Kikito terminal believe it is a nested child session. User
/// configuration such as `CLAUDE_CONFIG_DIR` or `ANTHROPIC_*` is not matched. Matching ignores
/// ASCII case because Windows environment variable names are case-insensitive.
pub fn is_inherited_claude_code_session_var(key: &OsStr) -> bool {
    let Some(key) = key.to_str() else {
        return false;
    };
    CLAUDE_CODE_SESSION_VAR_NAMES
        .iter()
        .any(|name| key.eq_ignore_ascii_case(name))
        || CLAUDE_CODE_SESSION_VAR_PREFIXES.iter().any(|prefix| {
            key.len() > prefix.len()
                && key.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        })
}

/// Names of the variables in `vars` that [`is_inherited_claude_code_session_var`] matches.
pub fn inherited_claude_code_session_var_names(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<OsString> {
    vars.into_iter()
        .map(|(key, _)| key)
        .filter(|key| is_inherited_claude_code_session_var(key))
        .collect()
}

#[cfg(test)]
#[path = "inherited_env_tests.rs"]
mod tests;
