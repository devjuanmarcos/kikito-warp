//! Project and terminal ownership for browser pages, independent of the rendering runtime.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;
use uuid::Uuid;

mod creation;
pub mod omnibox;
pub use creation::PreparedTabCreation;
mod mutation;
pub use mutation::{PreparedTabMutation, TabMutation};
mod document;
pub use document::PreparedDocumentUpdate;
mod runtime;
pub use runtime::{RuntimeAttachment, RuntimeBinding, RuntimeCommand};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProjectId(NonZeroU64);

impl ProjectId {
    pub fn new(value: u64) -> Option<Self> {
        NonZeroU64::new(value).map(Self)
    }

    pub fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BrowserSessionId(Uuid);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BrowserTabId(Uuid);

/// The terminal UUID comes from the shell session, never from whichever pane has focus.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct SessionOwner {
    pub project_id: ProjectId,
    pub terminal_session_id: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredTab {
    pub id: BrowserTabId,
    pub url: Url,
    pub title: String,
    pub pinned: bool,
    pub zoom: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredSession {
    pub id: BrowserSessionId,
    pub owner: SessionOwner,
    pub tabs: Vec<StoredTab>,
    pub selected_tab: Option<BrowserTabId>,
}

/// Only durable page metadata is stored. Runtime targets and access grants are not restored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrowserSnapshot {
    pub version: u32,
    pub sessions: Vec<StoredSession>,
}

impl BrowserSnapshot {
    /// Leaves out the blank tabs in `panels`, keyed by the panel's tab with the tab it belongs to.
    pub fn without_panels(mut self, panels: &HashMap<BrowserTabId, BrowserTabId>) -> Self {
        for session in &mut self.sessions {
            // A panel the user navigated somewhere is an ordinary page from then on.
            session
                .tabs
                .retain(|tab| !panels.contains_key(&tab.id) || tab.url.as_str() != "about:blank");
            let kept = |id: &BrowserTabId| session.tabs.iter().any(|tab| tab.id == *id);
            if let Some(selected) = session.selected_tab.filter(|id| !kept(id)) {
                session.selected_tab = panels
                    .get(&selected)
                    .copied()
                    .filter(kept)
                    .or_else(|| session.tabs.first().map(|tab| tab.id));
            }
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageLease {
    id: Uuid,
    session_id: BrowserSessionId,
    tab_id: BrowserTabId,
}

impl PageLease {
    pub fn session_id(self) -> BrowserSessionId {
        self.session_id
    }

    pub fn tab_id(self) -> BrowserTabId {
        self.tab_id
    }
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum BrowserError {
    #[error("browser metadata changed while saving")]
    StaleMetadata,
    #[error("terminal session UUID must not be nil")]
    InvalidOwner,
    #[error("browser session does not exist")]
    MissingSession,
    #[error("browser tab does not exist")]
    MissingTab,
    #[error("browser tab belongs to another session")]
    AccessDenied,
    #[error("browser tab is controlled by another connection")]
    Busy,
    #[error("browser tab is controlled by the user")]
    HumanControl,
    #[error("browser lease is stale or revoked")]
    StaleLease,
    #[error("browser URL must use HTTP(S) or about:blank")]
    InvalidUrl,
    #[error("invalid browser metadata snapshot")]
    InvalidSnapshot,
    #[error("browser zoom must be finite and between 0.25 and 5")]
    InvalidZoom,
    #[error("tab order must contain every owned tab exactly once")]
    InvalidTabOrder,
    #[error("browser runtime is already attached or initializing")]
    RuntimeBusy,
    #[error("browser runtime is not ready")]
    RuntimeUnavailable,
    #[error("browser runtime attachment is stale")]
    StaleRuntime,
    #[error("browser target identity is empty")]
    InvalidTargetId,
    #[error("browser target is already bound to another tab")]
    DuplicateTarget,
    #[error("browser commands are still draining")]
    RuntimeDraining,
    #[error("human control must be requested before sending input")]
    HumanControlRequired,
}

#[derive(Default)]
struct TabAccess {
    shared_with: HashSet<BrowserSessionId>,
    lease: Option<PageLease>,
    human_control: bool,
}

/// Owns page metadata and automation leases. The engine's global profile is managed separately.
#[derive(Default)]
pub struct BrowserModel {
    sessions: BTreeMap<BrowserSessionId, StoredSession>,
    by_owner: HashMap<SessionOwner, BrowserSessionId>,
    tab_sessions: HashMap<BrowserTabId, BrowserSessionId>,
    access: HashMap<BrowserTabId, TabAccess>,
    runtime: HashMap<BrowserTabId, runtime::RuntimeSlot>,
    issued: HashMap<BrowserTabId, HashSet<RuntimeCommand>>,
}

impl BrowserModel {
    pub fn ensure_session(
        &mut self,
        owner: SessionOwner,
    ) -> Result<BrowserSessionId, BrowserError> {
        if owner.terminal_session_id.is_some_and(|id| id.is_nil()) {
            return Err(BrowserError::InvalidOwner);
        }
        if let Some(id) = self.by_owner.get(&owner) {
            return Ok(*id);
        }
        let id = BrowserSessionId(Uuid::new_v4());
        self.sessions.insert(
            id,
            StoredSession {
                id,
                owner,
                tabs: Vec::new(),
                selected_tab: None,
            },
        );
        self.by_owner.insert(owner, id);
        Ok(id)
    }

    pub fn session(&self, id: BrowserSessionId) -> Result<&StoredSession, BrowserError> {
        self.sessions.get(&id).ok_or(BrowserError::MissingSession)
    }

    /// Sessions of a project without cloning the snapshot: the manual session first, then
    /// terminal sessions ordered by session id.
    pub fn sessions_for_project(&self, project: ProjectId) -> Vec<&StoredSession> {
        let mut sessions = self
            .sessions
            .values()
            .filter(|session| session.owner.project_id == project)
            .collect::<Vec<_>>();
        sessions.sort_by_key(|session| (session.owner.terminal_session_id.is_some(), session.id));
        sessions
    }

    pub fn is_human_controlled(&self, tab: BrowserTabId) -> bool {
        self.access
            .get(&tab)
            .is_some_and(|access| access.human_control)
    }

    pub fn has_agent_lease(&self, tab: BrowserTabId) -> bool {
        self.access
            .get(&tab)
            .is_some_and(|access| access.lease.is_some())
    }

    /// Trusted host lookup; agent discovery must use visible_tabs instead.
    pub fn tab_context(
        &self,
        tab: BrowserTabId,
    ) -> Result<(SessionOwner, &StoredTab), BrowserError> {
        let session = self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        let session = self.session(*session)?;
        let stored = session
            .tabs
            .iter()
            .find(|stored| stored.id == tab)
            .ok_or(BrowserError::MissingTab)?;
        Ok((session.owner, stored))
    }

    pub fn open_tab(
        &mut self,
        session: BrowserSessionId,
        url: &str,
    ) -> Result<BrowserTabId, BrowserError> {
        let url = parse_url(url)?;
        let session = self
            .sessions
            .get_mut(&session)
            .ok_or(BrowserError::MissingSession)?;
        let id = BrowserTabId(Uuid::new_v4());
        session.tabs.push(StoredTab {
            id,
            url,
            title: String::new(),
            pinned: false,
            zoom: 1.,
        });
        session.selected_tab.get_or_insert(id);
        self.tab_sessions.insert(id, session.id);
        self.access.insert(id, TabAccess::default());
        Ok(id)
    }

    /// Lists owned and explicitly shared tabs; no global target list is exposed to an agent.
    pub fn visible_tabs(&self, session: BrowserSessionId) -> Result<Vec<&StoredTab>, BrowserError> {
        self.session(session)?;
        Ok(self
            .sessions
            .values()
            .flat_map(|owner| owner.tabs.iter())
            .filter(|tab| self.can_access(session, tab.id))
            .collect())
    }

    fn can_access(&self, session: BrowserSessionId, tab: BrowserTabId) -> bool {
        self.tab_sessions.get(&tab) == Some(&session)
            || self
                .access
                .get(&tab)
                .is_some_and(|access| access.shared_with.contains(&session))
    }

    pub fn acquire(
        &mut self,
        session: BrowserSessionId,
        tab: BrowserTabId,
    ) -> Result<PageLease, BrowserError> {
        self.session(session)?;
        if !self.can_access(session, tab) {
            return Err(BrowserError::AccessDenied);
        }
        let drained = self.runtime_is_drained(tab);
        let access = self.access.get_mut(&tab).ok_or(BrowserError::MissingTab)?;
        if access.human_control {
            return Err(BrowserError::HumanControl);
        }
        if access.lease.is_some() {
            return Err(BrowserError::Busy);
        }
        if !drained {
            return Err(BrowserError::RuntimeDraining);
        }
        let lease = PageLease {
            id: Uuid::new_v4(),
            session_id: session,
            tab_id: tab,
        };
        access.lease = Some(lease);
        Ok(lease)
    }

    pub fn authorize(&self, lease: PageLease) -> Result<(), BrowserError> {
        if !self.can_access(lease.session_id, lease.tab_id)
            || self
                .access
                .get(&lease.tab_id)
                .and_then(|access| access.lease)
                != Some(lease)
        {
            return Err(BrowserError::StaleLease);
        }
        Ok(())
    }

    pub fn release(&mut self, lease: PageLease) -> Result<(), BrowserError> {
        self.authorize(lease)?;
        self.access
            .get_mut(&lease.tab_id)
            .ok_or(BrowserError::MissingTab)?
            .lease = None;
        Ok(())
    }

    /// Keeps the group's pages, while revoking every connection owned by this terminal/agent.
    pub fn disconnect(&mut self, session: BrowserSessionId) {
        for access in self.access.values_mut() {
            if access
                .lease
                .is_some_and(|lease| lease.session_id == session)
            {
                access.lease = None;
            }
        }
    }

    /// Called by the explicit user sharing action, after control-plane authorization.
    pub fn grant_access(
        &mut self,
        tab: BrowserTabId,
        session: BrowserSessionId,
    ) -> Result<(), BrowserError> {
        let owner = *self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        if self.session(owner)?.owner.project_id != self.session(session)?.owner.project_id {
            return Err(BrowserError::AccessDenied);
        }
        self.access
            .get_mut(&tab)
            .ok_or(BrowserError::MissingTab)?
            .shared_with
            .insert(session);
        Ok(())
    }

    pub fn revoke_access(
        &mut self,
        tab: BrowserTabId,
        session: BrowserSessionId,
    ) -> Result<(), BrowserError> {
        let access = self.access.get_mut(&tab).ok_or(BrowserError::MissingTab)?;
        access.shared_with.remove(&session);
        if access
            .lease
            .is_some_and(|lease| lease.session_id == session)
        {
            access.lease = None;
        }
        Ok(())
    }

    /// Revokes the lease. Runtime callers must cancel or drain already-issued commands before
    /// accepting human input.
    pub fn take_control(&mut self, tab: BrowserTabId) -> Result<(), BrowserError> {
        let access = self.access.get_mut(&tab).ok_or(BrowserError::MissingTab)?;
        access.lease = None;
        access.human_control = true;
        Ok(())
    }

    pub fn return_control(&mut self, tab: BrowserTabId) -> Result<(), BrowserError> {
        self.access
            .get_mut(&tab)
            .ok_or(BrowserError::MissingTab)?
            .human_control = false;
        Ok(())
    }

    pub fn navigate(&mut self, lease: PageLease, url: &str) -> Result<(), BrowserError> {
        self.authorize(lease)?;
        let url = parse_url(url)?;
        self.tab_mut(lease.tab_id)?.url = url;
        Ok(())
    }

    /// Records a committed main-document event from the trusted native controller.
    pub fn update_document(
        &mut self,
        tab: BrowserTabId,
        url: &str,
        title: String,
    ) -> Result<(), BrowserError> {
        let url = parse_url(url)?;
        let tab = self.tab_mut(tab)?;
        tab.url = url;
        tab.title = title;
        Ok(())
    }

    pub fn select_tab(
        &mut self,
        session: BrowserSessionId,
        tab: BrowserTabId,
    ) -> Result<(), BrowserError> {
        self.session(session)?;
        let owner = self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        if *owner != session {
            return Err(BrowserError::AccessDenied);
        }
        self.sessions
            .get_mut(&session)
            .ok_or(BrowserError::MissingSession)?
            .selected_tab = Some(tab);
        Ok(())
    }

    pub fn reorder_tabs(
        &mut self,
        session: BrowserSessionId,
        order: &[BrowserTabId],
    ) -> Result<(), BrowserError> {
        let session = self
            .sessions
            .get_mut(&session)
            .ok_or(BrowserError::MissingSession)?;
        let positions = order
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, index))
            .collect::<HashMap<_, _>>();
        if order.len() != session.tabs.len()
            || positions.len() != session.tabs.len()
            || session
                .tabs
                .iter()
                .any(|tab| !positions.contains_key(&tab.id))
        {
            return Err(BrowserError::InvalidTabOrder);
        }
        session.tabs.sort_by_key(|tab| positions[&tab.id]);
        Ok(())
    }

    pub fn set_pinned(&mut self, tab: BrowserTabId, pinned: bool) -> Result<(), BrowserError> {
        self.tab_mut(tab)?.pinned = pinned;
        Ok(())
    }

    pub fn set_zoom(&mut self, tab: BrowserTabId, zoom: f64) -> Result<(), BrowserError> {
        if !is_valid_zoom(zoom) {
            return Err(BrowserError::InvalidZoom);
        }
        self.tab_mut(tab)?.zoom = zoom;
        Ok(())
    }

    /// Transfers ownership and revokes automation access; the runtime must drain issued commands.
    pub fn move_tab_as_user(
        &mut self,
        tab: BrowserTabId,
        destination: BrowserSessionId,
    ) -> Result<(), BrowserError> {
        self.session(destination)?;
        let source = *self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        if source == destination {
            return Ok(());
        }
        let source_session = self
            .sessions
            .get_mut(&source)
            .ok_or(BrowserError::MissingSession)?;
        let index = source_session
            .tabs
            .iter()
            .position(|entry| entry.id == tab)
            .ok_or(BrowserError::MissingTab)?;
        let moved = source_session.tabs.remove(index);
        if source_session.selected_tab == Some(tab) {
            source_session.selected_tab = source_session.tabs.first().map(|entry| entry.id);
        }
        let destination_session = self
            .sessions
            .get_mut(&destination)
            .ok_or(BrowserError::MissingSession)?;
        destination_session.tabs.push(moved);
        destination_session.selected_tab.get_or_insert(tab);
        self.tab_sessions.insert(tab, destination);
        let access = self.access.get_mut(&tab).ok_or(BrowserError::MissingTab)?;
        access.lease = None;
        access.shared_with.clear();
        self.runtime.remove(&tab);
        Ok(())
    }

    fn tab_mut(&mut self, tab: BrowserTabId) -> Result<&mut StoredTab, BrowserError> {
        let owner = self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        self.sessions
            .get_mut(owner)
            .ok_or(BrowserError::MissingSession)?
            .tabs
            .iter_mut()
            .find(|entry| entry.id == tab)
            .ok_or(BrowserError::MissingTab)
    }

    pub fn close_tab(&mut self, lease: PageLease) -> Result<(), BrowserError> {
        self.authorize(lease)?;
        self.close_tab_as_user(lease.tab_id)
    }

    pub fn close_tab_as_user(&mut self, tab: BrowserTabId) -> Result<(), BrowserError> {
        let owner = self
            .tab_sessions
            .remove(&tab)
            .ok_or(BrowserError::MissingTab)?;
        let session = self
            .sessions
            .get_mut(&owner)
            .ok_or(BrowserError::MissingSession)?;
        session.tabs.retain(|entry| entry.id != tab);
        if session.selected_tab == Some(tab) {
            session.selected_tab = session.tabs.first().map(|entry| entry.id);
        }
        self.access.remove(&tab);
        self.runtime.remove(&tab);
        Ok(())
    }

    /// Returns tab IDs whose native controllers must be closed; no profile data is involved.
    pub fn remove_project(&mut self, project: ProjectId) -> Vec<BrowserTabId> {
        let sessions = self
            .sessions
            .values()
            .filter(|session| session.owner.project_id == project)
            .map(|session| session.id)
            .collect::<Vec<_>>();
        let mut removed = Vec::new();
        for id in sessions {
            if let Some(session) = self.sessions.remove(&id) {
                self.by_owner.remove(&session.owner);
                for tab in session.tabs {
                    self.tab_sessions.remove(&tab.id);
                    self.access.remove(&tab.id);
                    self.runtime.remove(&tab.id);
                    removed.push(tab.id);
                }
            }
        }
        removed
    }

    pub fn snapshot(&self) -> BrowserSnapshot {
        BrowserSnapshot {
            version: 1,
            sessions: self.sessions.values().cloned().collect(),
        }
    }

    pub fn restore(snapshot: BrowserSnapshot) -> Result<Self, BrowserError> {
        if snapshot.version != 1 {
            return Err(BrowserError::InvalidSnapshot);
        }
        let mut model = Self::default();
        for session in snapshot.sessions {
            if session.id.0.is_nil()
                || model.sessions.contains_key(&session.id)
                || model.by_owner.contains_key(&session.owner)
                || session
                    .owner
                    .terminal_session_id
                    .is_some_and(|id| id.is_nil())
            {
                return Err(BrowserError::InvalidSnapshot);
            }
            if session
                .selected_tab
                .is_some_and(|selected| !session.tabs.iter().any(|tab| tab.id == selected))
            {
                return Err(BrowserError::InvalidSnapshot);
            }
            for tab in &session.tabs {
                if tab.id.0.is_nil()
                    || model.tab_sessions.contains_key(&tab.id)
                    || parse_url(tab.url.as_str()).is_err()
                    || !is_valid_zoom(tab.zoom)
                {
                    return Err(BrowserError::InvalidSnapshot);
                }
                model.tab_sessions.insert(tab.id, session.id);
                model.access.insert(tab.id, TabAccess::default());
            }
            model.by_owner.insert(session.owner, session.id);
            model.sessions.insert(session.id, session);
        }
        Ok(model)
    }
}

fn is_valid_zoom(zoom: f64) -> bool {
    zoom.is_finite() && (0.25..=5.).contains(&zoom)
}

fn parse_url(value: &str) -> Result<Url, BrowserError> {
    let url = Url::parse(value).map_err(|_| BrowserError::InvalidUrl)?;
    if matches!(url.scheme(), "http" | "https") || value == "about:blank" {
        Ok(url)
    } else {
        Err(BrowserError::InvalidUrl)
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
