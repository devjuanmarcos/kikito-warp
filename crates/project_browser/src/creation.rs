use super::{
    BrowserError, BrowserModel, BrowserSnapshot, BrowserTabId, SessionOwner, StoredSession,
    TabAccess,
};

/// An unpublished tab and its durable snapshot. Commit only after the write is acknowledged.
pub struct PreparedTabCreation {
    before: Option<StoredSession>,
    snapshot: BrowserSnapshot,
    session: StoredSession,
    tab: BrowserTabId,
}

impl PreparedTabCreation {
    pub fn owner(&self) -> SessionOwner {
        self.session.owner
    }

    pub fn tab_id(&self) -> BrowserTabId {
        self.tab
    }

    pub fn snapshot(&self) -> &BrowserSnapshot {
        &self.snapshot
    }
}

impl BrowserModel {
    pub fn prepare_open_tab(
        &self,
        owner: SessionOwner,
        url: &str,
    ) -> Result<PreparedTabCreation, BrowserError> {
        let before = self
            .by_owner
            .get(&owner)
            .and_then(|id| self.sessions.get(id))
            .cloned();
        let mut staged = Self::restore(self.snapshot())?;
        let session = staged.ensure_session(owner)?;
        let tab = staged.open_tab(session, url)?;
        Ok(PreparedTabCreation {
            before,
            snapshot: staged.snapshot(),
            session: staged.session(session)?.clone(),
            tab,
        })
    }

    /// Existing controllers, grants and in-flight commands survive metadata publication.
    pub fn commit_open_tab(
        &mut self,
        prepared: PreparedTabCreation,
    ) -> Result<BrowserTabId, BrowserError> {
        let current = self
            .by_owner
            .get(&prepared.session.owner)
            .and_then(|id| self.sessions.get(id));
        if current != prepared.before.as_ref() {
            return Err(BrowserError::StaleMetadata);
        }
        let session = prepared.session;
        self.by_owner.insert(session.owner, session.id);
        self.tab_sessions.insert(prepared.tab, session.id);
        self.access.insert(prepared.tab, TabAccess::default());
        self.sessions.insert(session.id, session);
        Ok(prepared.tab)
    }
}

#[cfg(test)]
#[path = "creation_tests.rs"]
mod tests;
