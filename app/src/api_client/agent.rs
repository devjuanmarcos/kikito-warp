//! "Enviar para o chat": pastes a request (and its response) into a terminal running a coding
//! agent CLI such as Claude Code or Codex.

use warpui::{AppContext, SingletonEntity, UpdateView, ViewHandle, WindowId};

use crate::terminal::TerminalView;
use crate::terminal::cli_agent_sessions::CLIAgentSessionsModel;

const BRACKETED_PASTE_PREFIX: &str = "\x1b[200~";
const BRACKETED_PASTE_SUFFIX: &str = "\x1b[201~";

#[derive(Clone)]
pub(crate) struct AgentTarget {
    pub(crate) terminal: ViewHandle<TerminalView>,
    /// Agent name, for example "Claude Code".
    pub(crate) name: String,
    /// Where the agent runs (its working directory or project).
    pub(crate) location: String,
}

/// Terminals of `window_id` with a detected agent CLI session, oldest first.
pub(crate) fn agent_targets(window_id: WindowId, app: &AppContext) -> Vec<AgentTarget> {
    let sessions = CLIAgentSessionsModel::as_ref(app);
    app.views_of_type::<TerminalView>(window_id)
        .into_iter()
        .flatten()
        .filter_map(|terminal| {
            let session = sessions.session(terminal.id())?;
            let context = &session.session_context;
            let location = context
                .project
                .clone()
                .or_else(|| context.cwd.clone())
                .unwrap_or_else(|| "terminal do projeto".to_owned());
            Some(AgentTarget {
                terminal,
                name: session.agent.display_name().to_owned(),
                location,
            })
        })
        .collect()
}

/// Wraps `text` in a bracketed paste so agent CLIs take it as one pasted block and wait for the
/// user to press Enter instead of submitting line by line. A response is not trusted: an escape
/// sequence in it could end the paste early and type commands.
pub(crate) fn paste_payload(text: &str) -> String {
    let normalized: String = text
        .replace("\r\n", "\n")
        .replace('\n', "\r")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\r' | '\t'))
        .collect();
    format!("{BRACKETED_PASTE_PREFIX}{normalized}{BRACKETED_PASTE_SUFFIX}")
}

pub(crate) fn deliver(target: &AgentTarget, text: &str, app: &mut impl UpdateView) {
    let payload = paste_payload(text).into_bytes();
    target
        .terminal
        .update(app, |terminal, ctx| terminal.write_to_pty(payload, ctx));
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
