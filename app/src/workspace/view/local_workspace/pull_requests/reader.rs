//! Turns what GitHub answered into texts ready for the screen, off the UI thread.

use std::sync::Arc;

use kikito_pull_requests::{
    Answer, Check, Comment, Conclusion, Detail, Failure, FileChange, PullRequest, Reference, Store,
    Thread, clean_markdown, detail,
};
use markdown_parser::{FormattedText, parse_markdown_with_gfm_tables};

/// Longer texts are cut; the whole of it is on GitHub.
const MAX_TEXT_CHARS: usize = 20_000;

#[derive(Clone)]
pub(super) struct Words {
    pub(super) text: String,
    pub(super) formatted: Option<Arc<FormattedText>>,
}

impl Words {
    fn new(source: &str) -> Self {
        let mut text = clean_markdown(source);
        if let Some((cut, _)) = text.char_indices().nth(MAX_TEXT_CHARS) {
            text.truncate(cut);
            text.push_str("\n\n(texto cortado: veja o resto no GitHub)");
        }
        Self {
            formatted: parse_markdown_with_gfm_tables(&text).ok().map(Arc::new),
            text,
        }
    }
}

#[derive(Clone)]
pub(super) struct Remark {
    pub(super) author: String,
    pub(super) at: chrono::DateTime<chrono::Utc>,
    pub(super) conclusion: Option<Conclusion>,
    pub(super) words: Words,
}

impl Remark {
    fn new(comment: &Comment) -> Self {
        Self {
            author: comment.author.clone(),
            at: comment.at,
            conclusion: comment.conclusion,
            words: Words::new(&comment.body),
        }
    }
}

#[derive(Clone)]
pub(super) struct Conversation {
    pub(super) place: String,
    pub(super) resolved: bool,
    pub(super) outdated: bool,
    pub(super) remarks: Vec<Remark>,
    /// Comments that did not come in the answer.
    pub(super) missing: u64,
}

impl Conversation {
    fn new(thread: &Thread) -> Self {
        Self {
            place: thread.place(),
            resolved: thread.resolved,
            outdated: thread.outdated,
            remarks: thread.comments.iter().map(Remark::new).collect(),
            missing: thread.total.saturating_sub(thread.comments.len() as u64),
        }
    }
}

#[derive(Clone)]
pub(super) struct Page {
    pub(super) summary: PullRequest,
    pub(super) body: Words,
    pub(super) conversations: Vec<Conversation>,
    pub(super) remarks: Vec<Remark>,
    pub(super) checks: Vec<Check>,
    pub(super) files: Vec<FileChange>,
}

impl Page {
    fn new(detail: Detail) -> Self {
        Self {
            body: Words::new(&detail.body),
            conversations: detail.threads.iter().map(Conversation::new).collect(),
            remarks: detail.comments.iter().map(Remark::new).collect(),
            summary: detail.summary,
            checks: detail.checks,
            files: detail.files,
        }
    }
}

pub(super) fn read_page(reference: &Reference, store: &Store) -> Result<Answer<Page>, Failure> {
    Ok(detail(reference, store)?.map(Page::new))
}
