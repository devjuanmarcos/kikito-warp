use uuid::Uuid;

use super::{BrowserError, BrowserModel, BrowserTabId, PageLease};

/// Identifies one asynchronous native-controller creation attempt.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RuntimeAttachment {
    tab_id: BrowserTabId,
    generation: Uuid,
}

impl RuntimeAttachment {
    pub fn tab_id(self) -> BrowserTabId {
        self.tab_id
    }
}

/// Volatile native identity. Recreating a controller requires a new attachment generation.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct RuntimeBinding {
    attachment: RuntimeAttachment,
    target_id: String,
}

impl RuntimeBinding {
    pub fn tab_id(&self) -> BrowserTabId {
        self.attachment.tab_id
    }
    pub fn target_id(&self) -> &str {
        &self.target_id
    }
}

/// Tracks issued work until the native operation finishes, even after its lease is revoked.
#[must_use = "complete the command when native work finishes, including error paths"]
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct RuntimeCommand {
    binding: RuntimeBinding,
    id: Uuid,
}

impl RuntimeCommand {
    pub fn tab_id(&self) -> BrowserTabId {
        self.binding.tab_id()
    }
}

pub(super) struct RuntimeSlot {
    attachment: RuntimeAttachment,
    binding: Option<RuntimeBinding>,
}

impl BrowserModel {
    /// Reserves the tab before native creation; a late completion must present this ticket.
    pub fn prepare_runtime(
        &mut self,
        tab_id: BrowserTabId,
    ) -> Result<RuntimeAttachment, BrowserError> {
        if !self.tab_sessions.contains_key(&tab_id) {
            return Err(BrowserError::MissingTab);
        }
        if self.runtime.contains_key(&tab_id) {
            return Err(BrowserError::RuntimeBusy);
        }
        if !self.runtime_is_drained(tab_id) {
            return Err(BrowserError::RuntimeDraining);
        }
        let attachment = RuntimeAttachment {
            tab_id,
            generation: Uuid::new_v4(),
        };
        self.runtime.insert(
            tab_id,
            RuntimeSlot {
                attachment,
                binding: None,
            },
        );
        Ok(attachment)
    }

    pub fn bind_runtime(
        &mut self,
        attachment: RuntimeAttachment,
        target_id: &str,
    ) -> Result<RuntimeBinding, BrowserError> {
        let slot = self
            .runtime
            .get(&attachment.tab_id)
            .filter(|slot| slot.attachment == attachment)
            .ok_or(BrowserError::StaleRuntime)?;
        if slot.binding.is_some() {
            return Err(BrowserError::RuntimeBusy);
        }
        if target_id.is_empty() {
            return Err(BrowserError::InvalidTargetId);
        }
        if self.runtime.values().any(|slot| {
            slot.binding
                .as_ref()
                .is_some_and(|binding| binding.target_id == target_id)
        }) || self
            .issued
            .values()
            .flatten()
            .any(|command| command.binding.target_id == target_id)
        {
            return Err(BrowserError::DuplicateTarget);
        }
        let binding = RuntimeBinding {
            attachment,
            target_id: target_id.to_owned(),
        };
        self.runtime
            .get_mut(&attachment.tab_id)
            .ok_or(BrowserError::StaleRuntime)?
            .binding = Some(binding.clone());
        Ok(binding)
    }

    pub fn cancel_runtime_attachment(&mut self, attachment: RuntimeAttachment) -> bool {
        if self
            .runtime
            .get(&attachment.tab_id)
            .is_some_and(|slot| slot.attachment == attachment && slot.binding.is_none())
        {
            self.remove_runtime(attachment.tab_id);
            true
        } else {
            false
        }
    }

    /// Revokes queued access; the host still owns closing the controller and draining issued I/O.
    pub fn detach_runtime(&mut self, binding: &RuntimeBinding) -> bool {
        if self.current_binding(binding) {
            self.remove_runtime(binding.tab_id());
            true
        } else {
            false
        }
    }

    pub fn resolve_runtime(&self, lease: PageLease) -> Result<&RuntimeBinding, BrowserError> {
        self.authorize(lease)?;
        self.runtime_binding(lease.tab_id())
            .ok_or(BrowserError::RuntimeUnavailable)
    }

    /// Trusted lifecycle inspection; agent commands must use resolve_runtime.
    pub fn runtime_binding(&self, tab: BrowserTabId) -> Option<&RuntimeBinding> {
        self.runtime
            .get(&tab)
            .and_then(|slot| slot.binding.as_ref())
    }

    /// Rechecks a queued command's lease and generation immediately before issuing native I/O.
    pub fn authorize_runtime(
        &self,
        lease: PageLease,
        binding: &RuntimeBinding,
    ) -> Result<(), BrowserError> {
        if self.resolve_runtime(lease)? != binding {
            return Err(BrowserError::StaleRuntime);
        }
        Ok(())
    }

    /// Call immediately before native I/O, without yielding between validation and dispatch.
    pub fn begin_runtime_command(
        &mut self,
        lease: PageLease,
        binding: &RuntimeBinding,
    ) -> Result<RuntimeCommand, BrowserError> {
        self.authorize_runtime(lease, binding)?;
        let command = RuntimeCommand {
            binding: binding.clone(),
            id: Uuid::new_v4(),
        };
        self.issued
            .entry(binding.tab_id())
            .or_default()
            .insert(command.clone());
        Ok(command)
    }

    /// A client timeout or disconnect is not evidence that native work has finished.
    pub fn finish_runtime_command(&mut self, command: RuntimeCommand) -> bool {
        let Some(issued) = self.issued.get_mut(&command.tab_id()) else {
            return false;
        };
        let removed = issued.remove(&command);
        if issued.is_empty() {
            self.issued.remove(&command.tab_id());
        }
        removed
    }

    pub fn runtime_is_drained(&self, tab_id: BrowserTabId) -> bool {
        self.issued
            .get(&tab_id)
            .is_none_or(|issued| issued.is_empty())
    }

    pub fn authorize_human_input(&self, binding: &RuntimeBinding) -> Result<(), BrowserError> {
        if !self.current_binding(binding) {
            return Err(BrowserError::StaleRuntime);
        }
        if !self
            .access
            .get(&binding.tab_id())
            .is_some_and(|access| access.human_control)
        {
            return Err(BrowserError::HumanControlRequired);
        }
        if !self.runtime_is_drained(binding.tab_id()) {
            return Err(BrowserError::RuntimeDraining);
        }
        Ok(())
    }

    pub fn update_document_from_runtime(
        &mut self,
        binding: &RuntimeBinding,
        url: &str,
        title: String,
    ) -> Result<(), BrowserError> {
        if !self.current_binding(binding) {
            return Err(BrowserError::StaleRuntime);
        }
        self.update_document(binding.tab_id(), url, title)
    }

    fn current_binding(&self, binding: &RuntimeBinding) -> bool {
        self.runtime
            .get(&binding.tab_id())
            .and_then(|slot| slot.binding.as_ref())
            == Some(binding)
    }

    fn remove_runtime(&mut self, tab_id: BrowserTabId) {
        self.runtime.remove(&tab_id);
        if let Some(access) = self.access.get_mut(&tab_id) {
            access.lease = None;
        }
    }
}

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod tests;
