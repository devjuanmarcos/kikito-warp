//! Showing something in the page to the coding agent of the project.

use futures::channel::oneshot;
use project_browser::{BrowserTabId, SessionOwner};
use uuid::Uuid;
use warpui::ViewContext;
use warpui::r#async::executor::ForegroundTask;

use super::super::picker;
use super::BrowserView;
use crate::workspace::WorkspaceAction;

/// The tab whose page is waiting for the user to choose an element.
pub(super) struct Picking {
    pub(super) tab: BrowserTabId,
    /// Tells this wait from an earlier one on the same page.
    id: Uuid,
    /// Dropping it keeps a selection that has not started yet from starting.
    _task: ForegroundTask,
}

impl BrowserView {
    pub(super) fn is_picking(&self, tab: BrowserTabId) -> bool {
        self.picking
            .as_ref()
            .is_some_and(|picking| picking.tab == tab)
    }

    pub(super) fn toggle_picker(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(tab) = self.selected_tab(ctx) else {
            return;
        };
        let stop = self.is_picking(tab.id);
        self.cancel_picker(ctx);
        if stop {
            return;
        }
        // The selection takes over the mouse and keyboard, which the agent may be using.
        if !self.input_allowed(tab.id, ctx) {
            self.show_message("Assuma o controle da aba antes de apontar algo nela.", ctx);
            return;
        }
        let Some((binding, page)) = self.coordinator.as_ref(ctx).native_page(tab.id, ctx) else {
            self.show_message("A página ainda não foi criada.", ctx);
            return;
        };
        if let Err(error) = page.focus() {
            log::warn!("Browser page focus failed: {error:#}");
        }
        self.content_focused = true;
        ctx.focus_self();
        let (sender, picked) = oneshot::channel();
        let task = ctx.foreground_executor().spawn(async move {
            // The view that waits for the answer may be gone.
            let _ = sender.send(picker::pick(&page).await);
        });
        let id = Uuid::new_v4();
        self.picking = Some(Picking {
            tab: tab.id,
            id,
            _task: task,
        });
        self.error = None;
        ctx.spawn(async move { picked.await? }, move |me, result, ctx| {
            if me.picking.as_ref().is_none_or(|picking| picking.id != id) {
                return;
            }
            me.picking = None;
            ctx.notify();
            let elements = match result {
                Ok(elements) => elements,
                Err(error) => {
                    // Also how a page that navigated away during the selection ends it.
                    log::info!("Browser element selection ended: {error:#}");
                    return;
                }
            };
            if elements.is_empty() {
                return;
            }
            if let Some((owner, stored)) = me.find_tab(tab.id, ctx) {
                let text =
                    picker::elements_reference(&elements, &stored.url, Some(binding.target_id()));
                me.show_to_agent(text, owner, ctx);
            }
        });
        ctx.notify();
    }

    fn cancel_picker(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(picking) = self.picking.take() else {
            return;
        };
        if let Some((_, page)) = self.coordinator.as_ref(ctx).native_page(picking.tab, ctx)
            && let Err(error) =
                page.send_devtools_command("Runtime.evaluate", &picker::cancel_params())
        {
            log::warn!("Browser element selection was not cancelled: {error:#}");
        }
        ctx.notify();
    }

    pub(super) fn show_tab_to_agent(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        let Some((owner, stored)) = self.find_tab(tab, ctx) else {
            return;
        };
        let page = self.coordinator.as_ref(ctx).native_page(tab, ctx);
        let target = page.as_ref().map(|(binding, _)| binding.target_id());
        let text = picker::page_reference(&stored.title, &stored.url, target);
        self.show_to_agent(text, owner, ctx);
    }

    fn show_to_agent(&mut self, text: String, owner: SessionOwner, ctx: &mut ViewContext<Self>) {
        self.content_focused = false;
        self.return_keyboard_to_host(ctx);
        ctx.dispatch_typed_action_deferred(WorkspaceAction::ShowToLocalProjectAgent {
            text,
            terminal_session: owner.terminal_session_id,
        });
    }

    /// Puts a message for the user under the address bar.
    pub(crate) fn show_message(&mut self, message: &str, ctx: &mut ViewContext<Self>) {
        self.error = Some(message.to_owned());
        ctx.notify();
    }

    /// Closes the tabs an agent opened from a terminal that no longer exists.
    pub(crate) fn close_tabs_of_terminal(&mut self, session: Uuid, ctx: &mut ViewContext<Self>) {
        let tabs: Vec<_> = self
            .sessions(ctx)
            .into_iter()
            .filter(|stored| stored.owner.terminal_session_id == Some(session))
            .flat_map(|stored| stored.tabs)
            .map(|tab| tab.id)
            .collect();
        if self.owner.terminal_session_id == Some(session) {
            self.owner = self.manual_group();
            self.sync_omnibox(ctx);
        }
        self.closing.extend(tabs);
        self.close_queued_tabs(ctx);
        self.on_coordinator_changed(ctx);
    }
}
