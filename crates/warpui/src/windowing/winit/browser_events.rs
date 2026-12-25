use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use anyhow::Result;
use futures::StreamExt;
use futures::channel::mpsc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED, COREWEBVIEW2_WEB_ERROR_STATUS,
    ICoreWebView2, ICoreWebView2NewWindowRequestedEventArgs,
};
use webview2_com::{
    DocumentTitleChangedEventHandler, HistoryChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler, ProcessFailedEventHandler,
    SourceChangedEventHandler, WindowCloseRequestedEventHandler, take_pwstr,
};
use windows::core::{BOOL, PWSTR};

use super::BrowserPage;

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
    fn complete(&mut self, id: u64, success: bool, web_error: i32) -> bool {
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

struct Mailbox {
    state: BrowserNavigationState,
    latest: Result<BrowserNavigationState, String>,
    wake: mpsc::Sender<()>,
    awaiting_source: bool,
    /// Addresses the page asked to open in new windows, oldest first.
    new_windows: VecDeque<String>,
}

/// The address of a request for a new window that can open as a tab instead. Windows with their own
/// size are left alone: sign-in pop-ups talk back to the page that opened them.
fn new_tab_address(
    args: &ICoreWebView2NewWindowRequestedEventArgs,
) -> windows::core::Result<Option<String>> {
    unsafe {
        let mut has_size = BOOL::default();
        args.WindowFeatures()?.HasSize(&mut has_size)?;
        let mut uri = PWSTR::null();
        args.Uri(&mut uri)?;
        let uri = take_pwstr(uri);
        Ok((!has_size.as_bool() && opens_as_tab(&uri)).then_some(uri))
    }
}

/// Other schemes, such as `blob:` and `about:blank`, only work in the window the page itself opens.
fn opens_as_tab(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

enum DocumentEvent {
    Source,
    Title,
    Other,
}

impl Mailbox {
    fn publish(&mut self, webview: &ICoreWebView2, event: DocumentEvent) {
        self.note_document_event(event);
        self.latest = self
            .read_document(webview)
            .map(|()| self.state.clone())
            .map_err(|error| error.to_string());
        // A queued wake already covers the latest state; event bursts must not grow a GUI backlog.
        let _ = self.wake.try_send(());
    }

    /// Reports the last known document, because a dead process answers nothing about it.
    fn publish_failure(&mut self, kind: COREWEBVIEW2_PROCESS_FAILED_KIND) {
        let failure = match kind {
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => {
                BrowserProcessFailure::Renderer
            }
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                BrowserProcessFailure::Browser
            }
            // The browser restarts its helper processes on its own.
            _ => return,
        };
        self.state.failure = Some(failure);
        self.latest = Ok(self.state.clone());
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

    fn read_document(&mut self, webview: &ICoreWebView2) -> windows::core::Result<()> {
        unsafe {
            let mut url = PWSTR::null();
            webview.Source(&mut url)?;
            self.state.url = take_pwstr(url);
            let mut title = PWSTR::null();
            webview.DocumentTitle(&mut title)?;
            self.state.title = take_pwstr(title);
            let mut back = BOOL::default();
            let mut forward = BOOL::default();
            webview.CanGoBack(&mut back)?;
            webview.CanGoForward(&mut forward)?;
            self.state.can_go_back = back.as_bool();
            self.state.can_go_forward = forward.as_bool();
        }
        Ok(())
    }
}

enum Registration {
    Source(i64),
    Title(i64),
    History(i64),
    Starting(i64),
    Completed(i64),
    Close(i64),
    Failed(i64),
    NewWindow(i64),
}

/// Coalesced native state consumed asynchronously on the controller's STA thread.
pub struct BrowserNavigationObserver {
    webview: ICoreWebView2,
    registrations: Vec<Registration>,
    mailbox: Rc<RefCell<Mailbox>>,
    wake: mpsc::Receiver<()>,
}

impl BrowserNavigationObserver {
    pub async fn next(&mut self) -> Option<Result<BrowserNavigationState, String>> {
        self.wake.next().await?;
        Some(self.mailbox.borrow().latest.clone())
    }

    /// Addresses the page asked to open in new windows since the last call.
    pub fn take_new_windows(&mut self) -> Vec<String> {
        self.mailbox.borrow_mut().new_windows.drain(..).collect()
    }
}

impl Drop for BrowserNavigationObserver {
    fn drop(&mut self) {
        for registration in &self.registrations {
            unsafe {
                let _ = match *registration {
                    Registration::Source(token) => self.webview.remove_SourceChanged(token),
                    Registration::Title(token) => self.webview.remove_DocumentTitleChanged(token),
                    Registration::History(token) => self.webview.remove_HistoryChanged(token),
                    Registration::Starting(token) => self.webview.remove_NavigationStarting(token),
                    Registration::Completed(token) => {
                        self.webview.remove_NavigationCompleted(token)
                    }
                    Registration::Close(token) => self.webview.remove_WindowCloseRequested(token),
                    Registration::Failed(token) => self.webview.remove_ProcessFailed(token),
                    Registration::NewWindow(token) => self.webview.remove_NewWindowRequested(token),
                };
            }
        }
    }
}

impl BrowserPage {
    pub fn observe_navigation(&self) -> Result<BrowserNavigationObserver> {
        self.observe_navigation_with_source_gate(false)
    }

    /// Observes before dispatch, without treating the previous document as the requested one.
    pub fn navigate_observed(&self, url: &str) -> Result<BrowserNavigationObserver> {
        let observer = self.observe_navigation_with_source_gate(true)?;
        self.navigate(url)?;
        Ok(observer)
    }

    fn observe_navigation_with_source_gate(
        &self,
        awaiting_source: bool,
    ) -> Result<BrowserNavigationObserver> {
        anyhow::ensure!(!self.is_closed(), "browser page is closed");
        let (wake, receiver) = mpsc::channel(1);
        let mailbox = Rc::new(RefCell::new(Mailbox {
            state: BrowserNavigationState {
                document_revision: u64::from(!awaiting_source),
                ..Default::default()
            },
            latest: Ok(BrowserNavigationState::default()),
            wake,
            awaiting_source,
            new_windows: VecDeque::new(),
        }));
        let mut observer = BrowserNavigationObserver {
            webview: self.webview.clone(),
            registrations: Vec::new(),
            mailbox: mailbox.clone(),
            wake: receiver,
        };
        unsafe {
            let state = mailbox.clone();
            let handler = SourceChangedEventHandler::create(Box::new(move |sender, _args| {
                if let Some(webview) = sender {
                    state.borrow_mut().publish(&webview, DocumentEvent::Source);
                }
                Ok(())
            }));
            let mut token = 0;
            self.webview.add_SourceChanged(&handler, &mut token)?;
            observer.registrations.push(Registration::Source(token));

            let state = mailbox.clone();
            let handler =
                DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
                    if let Some(webview) = sender {
                        state.borrow_mut().publish(&webview, DocumentEvent::Title);
                    }
                    Ok(())
                }));
            self.webview
                .add_DocumentTitleChanged(&handler, &mut token)?;
            observer.registrations.push(Registration::Title(token));

            let state = mailbox.clone();
            let handler = HistoryChangedEventHandler::create(Box::new(move |sender, _args| {
                if let Some(webview) = sender {
                    state.borrow_mut().publish(&webview, DocumentEvent::Other);
                }
                Ok(())
            }));
            self.webview.add_HistoryChanged(&handler, &mut token)?;
            observer.registrations.push(Registration::History(token));

            let state = mailbox.clone();
            let handler = NavigationStartingEventHandler::create(Box::new(move |sender, args| {
                if let (Some(webview), Some(args)) = (sender, args) {
                    let mut id = 0;
                    args.NavigationId(&mut id)?;
                    let mut state = state.borrow_mut();
                    state.state.navigation = Some(BrowserNavigationStatus::Starting { id });
                    state.state.failure = None;
                    state.publish(&webview, DocumentEvent::Other);
                }
                Ok(())
            }));
            self.webview.add_NavigationStarting(&handler, &mut token)?;
            observer.registrations.push(Registration::Starting(token));

            let state = mailbox.clone();
            let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                if let (Some(webview), Some(args)) = (sender, args) {
                    let mut id = 0;
                    let mut success = BOOL::default();
                    let mut error = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                    args.NavigationId(&mut id)?;
                    args.IsSuccess(&mut success)?;
                    args.WebErrorStatus(&mut error)?;
                    let mut state = state.borrow_mut();
                    if state.state.complete(id, success.as_bool(), error.0) {
                        state.publish(&webview, DocumentEvent::Other);
                    }
                }
                Ok(())
            }));
            self.webview.add_NavigationCompleted(&handler, &mut token)?;
            observer.registrations.push(Registration::Completed(token));

            let state = mailbox.clone();
            let handler =
                WindowCloseRequestedEventHandler::create(Box::new(move |sender, _args| {
                    if let Some(webview) = sender {
                        let mut state = state.borrow_mut();
                        state.state.close_requested = true;
                        state.publish(&webview, DocumentEvent::Other);
                    }
                    Ok(())
                }));
            self.webview
                .add_WindowCloseRequested(&handler, &mut token)?;
            observer.registrations.push(Registration::Close(token));

            let state = mailbox.clone();
            let handler = ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    state.borrow_mut().publish_failure(kind);
                }
                Ok(())
            }));
            self.webview.add_ProcessFailed(&handler, &mut token)?;
            observer.registrations.push(Registration::Failed(token));

            let state = mailbox.clone();
            let handler = NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
                if let Some(args) = args
                    && let Some(address) = new_tab_address(&args)?
                {
                    args.SetHandled(true)?;
                    let mut state = state.borrow_mut();
                    state.new_windows.push_back(address);
                    let _ = state.wake.try_send(());
                }
                Ok(())
            }));
            self.webview.add_NewWindowRequested(&handler, &mut token)?;
            observer.registrations.push(Registration::NewWindow(token));
        }
        mailbox
            .borrow_mut()
            .publish(&self.webview, DocumentEvent::Other);
        Ok(observer)
    }
}

#[cfg(test)]
#[path = "browser_events_tests.rs"]
mod tests;
