//! Main-thread browser metadata shared by all project panes.

use std::sync::mpsc::SyncSender;

use futures::channel::oneshot;
use project_browser::{BrowserModel, BrowserSnapshot, BrowserTabId};
use warpui::r#async::executor::ForegroundTask;
use warpui::{Entity, SingletonEntity};

use crate::persistence::{self, ModelEvent};

#[cfg(any(windows, target_os = "macos"))]
mod extensions;
#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg(any(windows, target_os = "macos"))]
mod picker;
#[cfg(any(windows, target_os = "macos"))]
mod responsive;
#[cfg(any(windows, target_os = "macos"))]
mod split;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod view;
#[cfg(any(windows, target_os = "macos"))]
mod view_menu;
#[cfg(any(windows, target_os = "macos"))]
mod view_responsive;
#[cfg(any(windows, target_os = "macos"))]
mod view_split;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserNavigationAction {
    Back,
    Forward,
    Reload,
    Stop,
}

pub struct PendingTabOperation {
    tab: BrowserTabId,
    completion: oneshot::Receiver<Result<BrowserTabId, String>>,
}

impl PendingTabOperation {
    pub fn tab_id(&self) -> BrowserTabId {
        self.tab
    }

    pub async fn wait(self) -> Result<BrowserTabId, String> {
        self.completion
            .await
            .map_err(|_| "Browser coordinator closed before tab operation completed".to_owned())?
    }
}

pub type PendingTabCreation = PendingTabOperation;

/// Restored metadata stays unavailable after a load failure, preventing accidental replacement.
pub struct BrowserCoordinator {
    state: Result<BrowserModel, String>,
    writer: Option<SyncSender<ModelEvent>>,
    pending_metadata: Option<ForegroundTask>,
    pending_tab: Option<BrowserTabId>,
    creating_tab: bool,
    metadata_error: Option<String>,
    #[cfg(any(windows, target_os = "macos"))]
    native: native::NativeState,
}

impl BrowserCoordinator {
    pub(crate) fn restore(
        snapshot: Option<Result<BrowserSnapshot, String>>,
        writer: Option<SyncSender<ModelEvent>>,
    ) -> Self {
        let state = snapshot
            .ok_or_else(|| "Browser metadata could not be loaded".to_owned())
            .and_then(|snapshot| snapshot)
            .and_then(|snapshot| {
                BrowserModel::restore(snapshot).map_err(|error| error.to_string())
            });
        Self {
            state,
            writer,
            pending_metadata: None,
            pending_tab: None,
            creating_tab: false,
            metadata_error: None,
            #[cfg(any(windows, target_os = "macos"))]
            native: native::NativeState::default(),
        }
    }

    pub fn model(&self) -> Result<&BrowserModel, &str> {
        self.state.as_ref().map_err(String::as_str)
    }

    pub fn can_save(&self) -> bool {
        self.writer.is_some() && self.state.is_ok() && self.pending_metadata.is_none()
    }

    pub fn tab_creation_error(&self) -> Option<&str> {
        self.metadata_error.as_deref()
    }

    pub fn is_creating_tab(&self) -> bool {
        self.creating_tab && self.pending_metadata.is_some()
    }

    pub fn is_saving_metadata(&self) -> bool {
        self.pending_metadata.is_some()
    }

    pub fn metadata_error(&self) -> Option<&str> {
        self.metadata_error.as_deref()
    }

    /// Returns an owned future so callers release the GUI model borrow before awaiting SQLite.
    pub fn persist_current(&self) -> impl Future<Output = Result<(), String>> + use<> {
        let request = self.state.as_ref().map_err(Clone::clone).and_then(|model| {
            if self.pending_metadata.is_some() {
                return Err("Browser metadata operation is awaiting persistence".to_owned());
            }
            let writer = self
                .writer
                .as_ref()
                .ok_or_else(|| "Browser persistence writer is unavailable".to_owned())?;
            Ok(persistence::save_project_browser(writer, model.snapshot()))
        });
        async move { request?.await }
    }
}

impl Entity for BrowserCoordinator {
    type Event = ();
}

impl SingletonEntity for BrowserCoordinator {}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
