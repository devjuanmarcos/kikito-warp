use std::path::PathBuf;

use crate::session::{Session, SessionStatus, session_by_pid, session_for_shell, transcript_path};
use crate::steps::{Step, StepKind, StepState};
use crate::transcript::{Item, Transcript};

/// Searches on every read before they become rare, since each one lists the processes.
const EAGER_SEARCHES: usize = 15;

/// What a session is doing, as far as the person who left it alone is concerned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Situation {
    /// At its prompt, with no work seen since the watch began.
    Idle,
    Working,
    /// Asks to run the step it stopped on.
    Permission(Step),
    Question(String),
    /// Stopped on a dialog that the transcript does not describe.
    Waiting,
    Finished {
        answer: Option<String>,
    },
    Failed {
        message: String,
    },
    /// The person stopped it.
    Interrupted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub situation: Situation,
    /// The last message of the person. Not read while Claude works.
    pub prompt: Option<String>,
}

/// Follows the state of the Claude session of one shell. Reads files, so it belongs outside the
/// main thread.
pub struct SessionWatch {
    default: PathBuf,
    shell: u32,
    session: Option<Session>,
    transcript: Option<Transcript>,
    worked: bool,
    searches: usize,
}

impl SessionWatch {
    /// `default` is the settings folder of a Claude that was not told another one.
    pub fn new(default: PathBuf, shell: u32) -> Self {
        Self {
            default,
            shell,
            session: None,
            transcript: None,
            worked: false,
            searches: 0,
        }
    }

    /// `None` while no session is found.
    pub fn read(&mut self) -> Option<Observation> {
        let session = self
            .session
            .as_ref()
            .and_then(|session| session_by_pid(&session.claude, session.pid))
            .or_else(|| self.search())?;
        if self.session.as_ref().map(|known| &known.id) != Some(&session.id) {
            self.transcript = None;
            self.worked = false;
        }
        let status = session.status;
        let id = session.id.clone();
        let claude = session.claude.clone();
        self.session = Some(session);
        if status == SessionStatus::Working {
            self.worked = true;
            return Some(Observation {
                situation: Situation::Working,
                prompt: None,
            });
        }
        if status == SessionStatus::Idle && !self.worked {
            return Some(Observation {
                situation: Situation::Idle,
                prompt: None,
            });
        }
        if self.transcript.is_none() {
            self.transcript = transcript_path(&claude, &id).map(Transcript::new);
        }
        let Some(transcript) = &mut self.transcript else {
            return Some(observe(status, &[]));
        };
        // What was read before still describes the session if this read fails.
        let _ = transcript.follow();
        let items: Vec<&Item> = transcript.items().collect();
        Some(observe(status, &items))
    }

    fn search(&mut self) -> Option<Session> {
        self.searches += 1;
        if self.searches > EAGER_SEARCHES && !self.searches.is_multiple_of(EAGER_SEARCHES) {
            return None;
        }
        let session = session_for_shell(&self.default, self.shell)?;
        self.searches = 0;
        Some(session)
    }
}

/// Reads the state of a session that stopped after working.
fn observe(status: SessionStatus, items: &[&Item]) -> Observation {
    let asked = items
        .iter()
        .rposition(|item| matches!(item, Item::User { .. }));
    let prompt = asked.and_then(|position| match items[position] {
        Item::User { text, .. } => Some(text.clone()).filter(|text| !text.is_empty()),
        Item::Claude { .. }
        | Item::Steps(_)
        | Item::Interrupted
        | Item::Compacted
        | Item::Failure { .. } => None,
    });
    let turn = &items[asked.map_or(0, |position| position + 1)..];
    let situation = match status {
        SessionStatus::Working => Situation::Working,
        SessionStatus::Waiting => waiting(turn),
        SessionStatus::Idle => match turn.last() {
            Some(Item::Interrupted) => Situation::Interrupted,
            Some(Item::Failure { text }) => Situation::Failed {
                message: text.clone(),
            },
            Some(Item::Claude { text }) => Situation::Finished {
                answer: Some(text.clone()),
            },
            Some(Item::User { .. } | Item::Steps(_) | Item::Compacted) | None => {
                Situation::Finished { answer: None }
            }
        },
    };
    Observation { situation, prompt }
}

fn waiting(turn: &[&Item]) -> Situation {
    let step = turn
        .iter()
        .rev()
        .find_map(|item| match item {
            Item::Steps(steps) => Some(steps),
            Item::User { .. }
            | Item::Claude { .. }
            | Item::Interrupted
            | Item::Compacted
            | Item::Failure { .. } => None,
        })
        .and_then(|steps| steps.iter().find(|step| step.state == StepState::Running));
    match step {
        Some(step) if step.kind == StepKind::Question => Situation::Question(step.target.clone()),
        Some(step) => Situation::Permission(step.clone()),
        None => Situation::Waiting,
    }
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
