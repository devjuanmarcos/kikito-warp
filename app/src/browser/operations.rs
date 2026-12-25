use project_browser::{
    BrowserSnapshot, BrowserTabId, PreparedDocumentUpdate, PreparedTabCreation,
    PreparedTabMutation, ProjectId, SessionOwner, TabMutation,
};
use std::time::Duration;

use futures::future::{Either, select};
use warpui::ModelContext;
use warpui::r#async::Timer;

use super::super::{BrowserCoordinator, PendingTabCreation, PendingTabOperation};

/// How long a browser metadata write may wait for SQLite before the coordinator gives up on it.
/// Without a bound, a stalled writer would hold every later tab operation in the view's queue with
/// no feedback.
const METADATA_SAVE_TIMEOUT: Duration = Duration::from_secs(10);
const METADATA_SAVE_TIMEOUT_MESSAGE: &str =
    "O banco de dados local não respondeu a tempo; a alteração nas abas não foi salva.";

enum MetadataOperation {
    Create(PreparedTabCreation),
    Mutate(PreparedTabMutation),
    Document(PreparedDocumentUpdate),
}

impl MetadataOperation {
    fn tab_id(&self) -> BrowserTabId {
        match self {
            Self::Create(plan) => plan.tab_id(),
            Self::Mutate(plan) => plan.tab_id(),
            Self::Document(plan) => plan.tab_id(),
        }
    }

    fn project(&self) -> ProjectId {
        match self {
            Self::Create(plan) => plan.owner().project_id,
            Self::Mutate(plan) => plan.owner().project_id,
            Self::Document(plan) => plan.owner().project_id,
        }
    }

    fn snapshot(&self) -> &BrowserSnapshot {
        match self {
            Self::Create(plan) => plan.snapshot(),
            Self::Mutate(plan) => plan.snapshot(),
            Self::Document(plan) => plan.snapshot(),
        }
    }
}

impl BrowserCoordinator {
    pub(super) fn persist_native_document(
        &mut self,
        plan: PreparedDocumentUpdate,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        self.ensure_metadata_available()?;
        self.start_metadata_operation(MetadataOperation::Document(plan), ctx)
    }
    /// Trusted GUI entry point. Agent callers must first resolve terminal ownership.
    pub fn open_project_tab(
        &mut self,
        owner: SessionOwner,
        url: &str,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabCreation, String> {
        self.ensure_project_live(owner.project_id, ctx)?;
        self.ensure_metadata_available()?;
        let prepared = self
            .model()
            .map_err(str::to_owned)?
            .prepare_open_tab(owner, url)
            .map_err(|error| error.to_string())?;
        self.start_metadata_operation(MetadataOperation::Create(prepared), ctx)
    }

    /// Opens the blank tab an extension's panel for `anchor` is shown in.
    pub(crate) fn open_panel_tab(
        &mut self,
        owner: SessionOwner,
        anchor: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabCreation, String> {
        self.ensure_project_live(owner.project_id, ctx)?;
        self.ensure_metadata_available()?;
        let prepared = self
            .model()
            .map_err(str::to_owned)?
            .prepare_open_tab(owner, "about:blank")
            .map_err(|error| error.to_string())?;
        self.native.panels.insert(prepared.tab_id(), anchor);
        self.start_metadata_operation(MetadataOperation::Create(prepared), ctx)
    }

    pub fn select_project_tab(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        self.change_project_tab(tab, TabMutation::Select, ctx)
    }

    /// A human navigation intent revokes agent control; native dispatch follows the durable write.
    pub fn navigate_project_tab(
        &mut self,
        tab: BrowserTabId,
        url: &str,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        let mutation = TabMutation::navigate(url).map_err(|error| error.to_string())?;
        self.change_project_tab(tab, mutation, ctx)
    }

    pub fn close_project_tab(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        self.change_project_tab(tab, TabMutation::Close, ctx)
    }

    pub(crate) fn pin_project_tab(
        &mut self,
        tab: BrowserTabId,
        pinned: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        self.change_project_tab(tab, TabMutation::Pin(pinned), ctx)
    }

    /// Pauses agent writes on a tab. Input still has to wait for already-issued commands to drain.
    pub fn take_tab_control(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        // Pausing an agent must work while its navigation is still being persisted.
        self.project_is_live(tab, ctx)?;
        self.state
            .as_mut()
            .map_err(|error| error.clone())?
            .take_control(tab)
            .map_err(|error| error.to_string())?;
        ctx.notify();
        Ok(())
    }

    pub fn return_tab_control(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.project_is_live(tab, ctx)?;
        if self.pending_tab == Some(tab) {
            return Err("Browser metadata operation is awaiting persistence".into());
        }
        self.state
            .as_mut()
            .map_err(|error| error.clone())?
            .return_control(tab)
            .map_err(|error| error.to_string())?;
        ctx.notify();
        Ok(())
    }

    pub(super) fn ensure_metadata_available(&self) -> Result<(), String> {
        if self.pending_metadata.is_some() {
            return Err("Browser metadata operation is awaiting persistence".into());
        }
        self.model().map_err(str::to_owned)?;
        if self.writer.is_none() {
            return Err("Browser persistence writer is unavailable".into());
        }
        Ok(())
    }

    fn change_project_tab(
        &mut self,
        tab: BrowserTabId,
        mutation: TabMutation,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        self.project_is_live(tab, ctx)?;
        self.ensure_metadata_available()?;
        match &mutation {
            TabMutation::Select | TabMutation::Pin(_) => {}
            TabMutation::Navigate(..) | TabMutation::Close => {
                self.state
                    .as_mut()
                    .map_err(|error| error.clone())?
                    .take_control(tab)
                    .map_err(|error| error.to_string())?;
                ctx.notify();
            }
        }
        if let TabMutation::Navigate(..) = &mutation {
            let tickets = self
                .native
                .pending
                .keys()
                .filter(|ticket| ticket.tab_id() == tab)
                .copied()
                .collect::<Vec<_>>();
            for ticket in tickets {
                self.cancel_native_page(ticket, ctx);
            }
        }
        let prepared = self
            .model()
            .map_err(str::to_owned)?
            .prepare_user_tab_mutation(tab, mutation)
            .map_err(|error| error.to_string())?;
        self.start_metadata_operation(MetadataOperation::Mutate(prepared), ctx)
    }

    fn start_metadata_operation(
        &mut self,
        operation: MetadataOperation,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabOperation, String> {
        let writer = self
            .writer
            .as_ref()
            .ok_or("Browser persistence writer is unavailable")?;
        let snapshot = operation
            .snapshot()
            .clone()
            .without_panels(&self.native.panels);
        let saved = crate::persistence::save_project_browser(writer, snapshot);
        let tab = operation.tab_id();
        let app = ctx.weak_app();
        let coordinator = ctx.handle();
        let (response, completion) = futures::channel::oneshot::channel();
        self.metadata_error = None;
        self.creating_tab = matches!(operation, MetadataOperation::Create(..));
        self.pending_tab = Some(tab);
        self.pending_metadata = Some(ctx.foreground_executor().spawn(async move {
            let result = match select(
                Box::pin(saved),
                Box::pin(Timer::after(METADATA_SAVE_TIMEOUT)),
            )
            .await
            {
                Either::Left((result, _)) => result,
                Either::Right(_) => {
                    log::warn!("Browser metadata write timed out after {METADATA_SAVE_TIMEOUT:?}");
                    Err(METADATA_SAVE_TIMEOUT_MESSAGE.to_owned())
                }
            };
            if let Some(mut app) = app.upgrade() {
                app.update(move |ctx| {
                    if let Some(handle) = coordinator.upgrade(ctx) {
                        handle.update(ctx, move |coordinator, ctx| {
                            let result =
                                coordinator.complete_metadata_operation(operation, result, ctx);
                            let _ = response.send(result);
                        });
                    }
                });
            }
        }));
        ctx.notify();
        Ok(PendingTabOperation { tab, completion })
    }

    fn complete_metadata_operation(
        &mut self,
        operation: MetadataOperation,
        saved: Result<(), String>,
        ctx: &mut ModelContext<Self>,
    ) -> Result<BrowserTabId, String> {
        if let Some(task) = self.pending_metadata.take() {
            task.detach();
        }
        self.pending_tab = None;
        self.creating_tab = false;
        let document_binding = match &operation {
            MetadataOperation::Document(plan) => Some(plan.binding().clone()),
            MetadataOperation::Create(..) | MetadataOperation::Mutate(..) => None,
        };
        let closing = match &operation {
            MetadataOperation::Mutate(plan) => match plan.mutation() {
                TabMutation::Close => Some(plan.tab_id()),
                TabMutation::Select | TabMutation::Navigate(..) | TabMutation::Pin(_) => None,
            },
            MetadataOperation::Create(..) | MetadataOperation::Document(..) => None,
        };
        let result = saved.and_then(|()| {
            self.ensure_project_live(operation.project(), ctx)?;
            let (tab, navigation) = match operation {
                MetadataOperation::Create(plan) => (
                    self.state
                        .as_mut()
                        .map_err(|error| error.clone())?
                        .commit_open_tab(plan)
                        .map_err(|error| error.to_string())?,
                    None,
                ),
                MetadataOperation::Mutate(plan) => {
                    let navigation = match plan.mutation() {
                        TabMutation::Navigate(url) => Some(url.clone()),
                        TabMutation::Select | TabMutation::Close | TabMutation::Pin(_) => None,
                    };
                    (
                        self.state
                            .as_mut()
                            .map_err(|error| error.clone())?
                            .commit_user_tab_mutation(plan)
                            .map_err(|error| error.to_string())?,
                        navigation,
                    )
                }
                MetadataOperation::Document(plan) => (
                    self.state
                        .as_mut()
                        .map_err(|error| error.clone())?
                        .commit_document_update(plan)
                        .map_err(|error| error.to_string())?,
                    None,
                ),
            };
            if let Some(url) = &navigation
                && let Some((binding, page)) = self.native_page(tab, ctx)
            {
                self.model()
                    .map_err(str::to_owned)?
                    .authorize_human_input(&binding)
                    .map_err(|error| error.to_string())?;
                self.navigate_native_page(binding, page, url.as_str(), ctx)?;
            } else if navigation.is_some()
                && let Some(binding) = self
                    .model()
                    .map_err(str::to_owned)?
                    .runtime_binding(tab)
                    .cloned()
            {
                self.state
                    .as_mut()
                    .map_err(|error| error.clone())?
                    .detach_runtime(&binding);
                return Err(
                    "Browser controller is unavailable; the navigation intent was saved".into(),
                );
            }
            Ok(tab)
        });
        self.collect_retired_pages();
        if let Some(tab) = closing
            && result.is_err()
        {
            self.resume_native_observation(tab, ctx);
        }
        if let Ok(tab) = &result
            && self
                .model()
                .is_ok_and(|model| model.tab_context(*tab).is_err())
        {
            self.native.errors.remove(tab);
        }
        self.metadata_error = result.as_ref().err().cloned();
        if let Some(binding) = document_binding {
            self.complete_native_document(
                binding,
                result.as_ref().map(|_| ()).map_err(Clone::clone),
            );
        }
        self.flush_document_updates(ctx);
        ctx.notify();
        result
    }

    pub(super) fn collect_retired_pages(&mut self) {
        self.prune_navigation_observers();
        if let Ok(model) = &self.state {
            let creating = self.pending_tab;
            self.native
                .panels
                .retain(|tab, _| creating == Some(*tab) || model.tab_context(*tab).is_ok());
            self.native
                .muted
                .retain(|tab| model.tab_context(*tab).is_ok());
        }
        if let (Ok(model), Some(runtime)) = (&self.state, &mut self.native.runtime) {
            let errors = runtime.collect_retired(model);
            self.native.cleanup_error = (!errors.is_empty()).then(|| errors.join("; "));
        }
    }
}

#[cfg(test)]
#[path = "operations_tests.rs"]
mod tests;
