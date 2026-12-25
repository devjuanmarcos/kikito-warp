use url::Url;

use super::{
    BrowserError, BrowserModel, BrowserSnapshot, BrowserTabId, SessionOwner, StoredSession,
    parse_url,
};

#[derive(Clone, Debug, PartialEq)]
pub enum TabMutation {
    Select,
    Navigate(Url),
    Close,
    /// Pinned tabs come before the others.
    Pin(bool),
}

impl TabMutation {
    pub fn navigate(url: &str) -> Result<Self, BrowserError> {
        parse_url(url).map(Self::Navigate)
    }
}

/// GUI metadata staged without changing live controllers; navigation and close require human control.
pub struct PreparedTabMutation {
    before: StoredSession,
    after: StoredSession,
    snapshot: BrowserSnapshot,
    tab: BrowserTabId,
    mutation: TabMutation,
}

impl PreparedTabMutation {
    pub fn tab_id(&self) -> BrowserTabId {
        self.tab
    }

    pub fn owner(&self) -> SessionOwner {
        self.before.owner
    }

    pub fn mutation(&self) -> &TabMutation {
        &self.mutation
    }

    pub fn snapshot(&self) -> &BrowserSnapshot {
        &self.snapshot
    }
}

impl BrowserModel {
    pub fn prepare_user_tab_mutation(
        &self,
        tab: BrowserTabId,
        mutation: TabMutation,
    ) -> Result<PreparedTabMutation, BrowserError> {
        let session = *self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        self.authorize_tab_mutation(tab, &mutation)?;
        let before = self.session(session)?.clone();
        let mut staged = Self::restore(self.snapshot())?;
        match &mutation {
            TabMutation::Select => staged.select_tab(session, tab)?,
            TabMutation::Navigate(url) => {
                staged.update_document(tab, url.as_str(), String::new())?
            }
            TabMutation::Close => staged.close_tab_as_user(tab)?,
            TabMutation::Pin(pinned) => {
                staged.set_pinned(tab, *pinned)?;
                if let Some(session) = staged.sessions.get_mut(&session) {
                    session.tabs.sort_by_key(|tab| !tab.pinned);
                }
            }
        }
        Ok(PreparedTabMutation {
            before,
            after: staged.session(session)?.clone(),
            snapshot: staged.snapshot(),
            tab,
            mutation,
        })
    }

    pub fn commit_user_tab_mutation(
        &mut self,
        prepared: PreparedTabMutation,
    ) -> Result<BrowserTabId, BrowserError> {
        if self.sessions.get(&prepared.before.id) != Some(&prepared.before) {
            return Err(BrowserError::StaleMetadata);
        }
        self.authorize_tab_mutation(prepared.tab, &prepared.mutation)?;
        match prepared.mutation {
            TabMutation::Close => self.close_tab_as_user(prepared.tab)?,
            TabMutation::Select | TabMutation::Navigate(..) | TabMutation::Pin(_) => {}
        }
        self.sessions.insert(prepared.after.id, prepared.after);
        Ok(prepared.tab)
    }

    fn authorize_tab_mutation(
        &self,
        tab: BrowserTabId,
        mutation: &TabMutation,
    ) -> Result<(), BrowserError> {
        match mutation {
            TabMutation::Select | TabMutation::Pin(_) => Ok(()),
            TabMutation::Navigate(url) => {
                parse_url(url.as_str())?;
                self.require_human_control(tab)?;
                if !self.runtime_is_drained(tab) {
                    return Err(BrowserError::RuntimeDraining);
                }
                Ok(())
            }
            TabMutation::Close => self.require_human_control(tab),
        }
    }

    fn require_human_control(&self, tab: BrowserTabId) -> Result<(), BrowserError> {
        if self
            .access
            .get(&tab)
            .is_some_and(|access| access.human_control)
        {
            Ok(())
        } else {
            Err(BrowserError::HumanControlRequired)
        }
    }
}

#[cfg(test)]
#[path = "mutation_tests.rs"]
mod tests;
