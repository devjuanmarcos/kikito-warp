use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use kikito_conversation::{
    Item, Limits, Session, SessionStatus, Step, Transcript, claude_folder, limits_enabled,
    limits_folder, model_name, read_limits, session_by_pid, session_for_shell, transcript_path,
};
use markdown_parser::{FormattedText, parse_markdown_with_gfm_tables};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Entry {
    User {
        text: String,
        images: usize,
    },
    Claude {
        text: String,
        formatted: Option<Arc<FormattedText>>,
        /// Record of the answer, to continue from it.
        id: Option<String>,
    },
    Steps(Vec<Step>),
    Interrupted,
    Compacted,
    Failure {
        text: String,
    },
}

/// What the chat shows, replaced as a whole on each change.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Content {
    pub session: Option<Session>,
    pub started: bool,
    pub unrecognized: bool,
    /// Entries by their position in the conversation, which never changes.
    pub entries: Vec<(usize, Entry)>,
    pub shortened: bool,
    pub queued: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub branch: Option<String>,
    pub context_tokens: Option<u64>,
    pub limits: Limits,
    pub limits_enabled: bool,
}

impl Content {
    pub fn status(&self) -> SessionStatus {
        self.session
            .as_ref()
            .map_or(SessionStatus::Idle, |session| session.status)
    }
}

/// Follows the Claude session of one shell. Used outside the main thread.
pub(super) struct Reader {
    /// The settings folder of a Claude that was not told another one.
    default: Option<PathBuf>,
    shell: u32,
    session: Option<Session>,
    transcript: Option<Transcript>,
    /// Answers already formatted, with their text: a rewind gives a position to another answer.
    formatted: BTreeMap<usize, (String, Arc<FormattedText>)>,
}

impl Reader {
    pub fn new(shell: u32) -> Self {
        Self {
            default: claude_folder(),
            shell,
            session: None,
            transcript: None,
            formatted: BTreeMap::new(),
        }
    }

    pub fn read(&mut self) -> Result<Content> {
        let Some(default) = self.default.as_deref() else {
            return Ok(Content::default());
        };
        let session = self
            .session
            .as_ref()
            .and_then(|session| session_by_pid(&session.claude, session.pid))
            .or_else(|| session_for_shell(default, self.shell));
        let changed = session.as_ref().map(|session| &session.id)
            != self.session.as_ref().map(|session| &session.id);
        if changed {
            self.transcript = None;
            self.formatted.clear();
        }
        self.session = session;
        let Some(session) = &self.session else {
            return Ok(Content::default());
        };
        if self.transcript.is_none() {
            self.transcript = transcript_path(&session.claude, &session.id).map(Transcript::new);
        }
        let limits = limits_folder()
            .and_then(|folder| read_limits(&folder, &session.id))
            .unwrap_or_default();
        let mut content = Content {
            session: Some(session.clone()),
            model: limits.model.clone(),
            limits,
            limits_enabled: limits_enabled(&session.claude),
            ..Default::default()
        };
        let Some(transcript) = &mut self.transcript else {
            return Ok(content);
        };
        transcript.follow()?;
        let first = transcript.first_position();
        self.formatted = self.formatted.split_off(&first);
        content.entries = (first..)
            .zip(transcript.items())
            .map(|(position, item)| {
                (
                    position,
                    entry(
                        position,
                        item,
                        transcript.answer_id(position),
                        &mut self.formatted,
                    ),
                )
            })
            .collect();
        content.started = !content.entries.is_empty();
        content.unrecognized = transcript.is_unrecognized();
        content.shortened = transcript.is_shortened();
        content.queued = transcript.queued().map(str::to_owned).collect();
        content.effort = transcript.effort().map(str::to_owned);
        content.branch = transcript.branch().map(str::to_owned);
        content.context_tokens = transcript.context_tokens();
        // The transcript knows a model switch before the next status line does.
        content.model = transcript.model().map(model_name).or(content.model);
        Ok(content)
    }
}

fn entry(
    position: usize,
    item: &Item,
    id: Option<&str>,
    cache: &mut BTreeMap<usize, (String, Arc<FormattedText>)>,
) -> Entry {
    match item {
        Item::User { text, images } => Entry::User {
            text: text.clone(),
            images: *images,
        },
        Item::Claude { text } => {
            let cached = cache
                .get(&position)
                .filter(|(cached, _)| cached == text)
                .map(|(_, formatted)| formatted.clone());
            let formatted = cached.or_else(|| {
                let formatted = Arc::new(parse_markdown_with_gfm_tables(text).ok()?);
                cache.insert(position, (text.clone(), formatted.clone()));
                Some(formatted)
            });
            Entry::Claude {
                text: text.clone(),
                formatted,
                id: id.map(str::to_owned),
            }
        }
        Item::Steps(steps) => Entry::Steps(steps.clone()),
        Item::Interrupted => Entry::Interrupted,
        Item::Compacted => Entry::Compacted,
        Item::Failure { text } => Entry::Failure { text: text.clone() },
    }
}
