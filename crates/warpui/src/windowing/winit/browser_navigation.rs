//! What a page tells the host about its document, whichever engine renders it.

use std::collections::VecDeque;

use futures::channel::mpsc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserNavigationStatus {
    Starting {
        id: u64,
    },
    Completed {
        id: u64,
        success: bool,
        web_error: i32,
    },
}

/// A process the page cannot live without ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserProcessFailure {
    /// Only this page's content is gone; reloading starts it again.
    Renderer,
    /// Every page of the browser is gone, and their controllers no longer work.
    Browser,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserNavigationState {
    pub document_revision: u64,
    pub source_revision: u64,
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub navigation: Option<BrowserNavigationStatus>,
    /// The page asked to close its window (`window.close()`); the host should close the tab.
    pub close_requested: bool,
    /// Cleared by the next navigation.
    pub failure: Option<BrowserProcessFailure>,
}

impl BrowserNavigationState {
    pub(super) fn complete(&mut self, id: u64, success: bool, web_error: i32) -> bool {
        let current = match self.navigation {
            Some(BrowserNavigationStatus::Starting { id })
            | Some(BrowserNavigationStatus::Completed { id, .. }) => Some(id),
            None => None,
        };
        if current.is_some_and(|current| current != id) {
            return false;
        }
        self.navigation = Some(BrowserNavigationStatus::Completed {
            id,
            success,
            web_error,
        });
        true
    }
}

pub(super) struct Mailbox {
    pub(super) state: BrowserNavigationState,
    pub(super) latest: Result<BrowserNavigationState, String>,
    wake: mpsc::Sender<()>,
    awaiting_source: bool,
    /// Addresses the page asked to open in new windows, oldest first.
    pub(super) new_windows: VecDeque<String>,
}

/// Other schemes, such as `blob:` and `about:blank`, only work in the window the page itself opens.
pub(super) fn opens_as_tab(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

#[derive(Clone, Copy)]
pub(super) enum DocumentEvent {
    Source,
    Title,
    Other,
}

/// What the engine says about the current document.
pub(super) struct Document {
    pub(super) url: String,
    pub(super) title: String,
    pub(super) can_go_back: bool,
    pub(super) can_go_forward: bool,
}

impl Mailbox {
    pub(super) fn new(awaiting_source: bool) -> (Self, mpsc::Receiver<()>) {
        let (wake, receiver) = mpsc::channel(1);
        let mailbox = Self {
            state: BrowserNavigationState {
                document_revision: u64::from(!awaiting_source),
                ..Default::default()
            },
            latest: Ok(BrowserNavigationState::default()),
            wake,
            awaiting_source,
            new_windows: VecDeque::new(),
        };
        (mailbox, receiver)
    }

    pub(super) fn publish(&mut self, document: Result<Document, String>, event: DocumentEvent) {
        self.note_document_event(event);
        self.latest = document.map(|document| {
            self.state.url = document.url;
            self.state.title = document.title;
            self.state.can_go_back = document.can_go_back;
            self.state.can_go_forward = document.can_go_forward;
            self.state.clone()
        });
        self.wake();
    }

    /// Reports the last known document, because a dead process answers nothing about it.
    pub(super) fn publish_failure(&mut self, failure: BrowserProcessFailure) {
        self.state.failure = Some(failure);
        self.latest = Ok(self.state.clone());
        self.wake();
    }

    pub(super) fn open_window(&mut self, address: String) {
        self.new_windows.push_back(address);
        self.wake();
    }

    /// A queued wake already covers the latest state; event bursts must not grow a GUI backlog.
    fn wake(&mut self) {
        let _ = self.wake.try_send(());
    }

    fn note_document_event(&mut self, event: DocumentEvent) {
        match event {
            DocumentEvent::Source => {
                self.awaiting_source = false;
                self.state.document_revision = self.state.document_revision.saturating_add(1);
                self.state.source_revision = self.state.source_revision.saturating_add(1);
            }
            DocumentEvent::Title => {
                if !self.awaiting_source {
                    self.state.document_revision = self.state.document_revision.saturating_add(1);
                }
            }
            DocumentEvent::Other => {}
        }
    }
}

#[cfg(test)]
#[path = "browser_navigation_tests.rs"]
mod tests;
