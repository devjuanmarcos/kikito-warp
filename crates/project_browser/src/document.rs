use super::{
    BrowserError, BrowserModel, BrowserSnapshot, BrowserTabId, RuntimeBinding, SessionOwner,
    StoredSession, parse_url,
};

/// Native document metadata staged for publication after persistence acknowledgement.
pub struct PreparedDocumentUpdate {
    before: StoredSession,
    after: StoredSession,
    snapshot: BrowserSnapshot,
    binding: RuntimeBinding,
}

impl PreparedDocumentUpdate {
    pub fn tab_id(&self) -> BrowserTabId {
        self.binding.tab_id()
    }

    pub fn owner(&self) -> SessionOwner {
        self.before.owner
    }

    pub fn binding(&self) -> &RuntimeBinding {
        &self.binding
    }

    pub fn snapshot(&self) -> &BrowserSnapshot {
        &self.snapshot
    }
}

impl BrowserModel {
    pub fn prepare_document_update(
        &self,
        binding: &RuntimeBinding,
        url: &str,
        title: String,
    ) -> Result<Option<PreparedDocumentUpdate>, BrowserError> {
        self.require_document_binding(binding)?;
        let url = parse_url(url)?;
        let tab = binding.tab_id();
        let (_, document) = self.tab_context(tab)?;
        if document.url == url && document.title == title {
            return Ok(None);
        }
        let session = *self
            .tab_sessions
            .get(&tab)
            .ok_or(BrowserError::MissingTab)?;
        let before = self.session(session)?.clone();
        let mut staged = Self::restore(self.snapshot())?;
        staged.update_document(tab, url.as_str(), title)?;
        Ok(Some(PreparedDocumentUpdate {
            before,
            after: staged.session(session)?.clone(),
            snapshot: staged.snapshot(),
            binding: binding.clone(),
        }))
    }

    pub fn commit_document_update(
        &mut self,
        prepared: PreparedDocumentUpdate,
    ) -> Result<BrowserTabId, BrowserError> {
        self.require_document_binding(&prepared.binding)?;
        if self.sessions.get(&prepared.before.id) != Some(&prepared.before) {
            return Err(BrowserError::StaleMetadata);
        }
        let tab = prepared.tab_id();
        self.sessions.insert(prepared.after.id, prepared.after);
        Ok(tab)
    }

    fn require_document_binding(&self, binding: &RuntimeBinding) -> Result<(), BrowserError> {
        if self.runtime_binding(binding.tab_id()) == Some(binding) {
            Ok(())
        } else {
            Err(BrowserError::StaleRuntime)
        }
    }
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
