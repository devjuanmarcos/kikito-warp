use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use project_browser::{BrowserTabId, RuntimeBinding};
use warpui::r#async::executor::ForegroundTask;
use warpui::windowing::winit::browser::{
    BrowserNavigationObserver, BrowserNavigationState, BrowserPage, BrowserProcessFailure,
};
use warpui::{AppContext, ModelContext};

use super::super::BrowserCoordinator;

#[derive(Default)]
pub(super) struct NavigationState {
    tasks: HashMap<RuntimeBinding, ForegroundTask>,
    latest: HashMap<RuntimeBinding, Result<BrowserNavigationState, String>>,
    pending: HashMap<RuntimeBinding, BrowserNavigationState>,
    order: VecDeque<RuntimeBinding>,
    document_errors: HashMap<RuntimeBinding, String>,
    /// Pages that asked to close while other metadata was being saved.
    close_requests: VecDeque<RuntimeBinding>,
    /// Tabs and addresses of the new windows pages asked for, until a browser pane opens them.
    new_windows: Vec<(BrowserTabId, String)>,
}

impl NavigationState {
    /// A navigation of this page is observed but not yet persisted.
    pub(super) fn has_unsaved_document(&self, binding: &RuntimeBinding) -> bool {
        self.pending.contains_key(binding)
    }
}

impl BrowserCoordinator {
    pub fn native_navigation_state(
        &self,
        tab: BrowserTabId,
        ctx: &AppContext,
    ) -> Option<&Result<BrowserNavigationState, String>> {
        self.project_is_live(tab, ctx).ok()?;
        let binding = self.model().ok()?.runtime_binding(tab)?;
        self.native.navigation.latest.get(binding)
    }

    pub(super) fn observe_native_navigation(
        &mut self,
        binding: RuntimeBinding,
        page: Rc<BrowserPage>,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.native.navigation.tasks.contains_key(&binding) {
            return;
        }
        let observer = match page.observe_navigation() {
            Ok(observer) => observer,
            Err(error) => {
                self.receive_native_navigation(binding, Err(error.to_string()), ctx);
                return;
            }
        };
        self.subscribe_native_navigation(binding, observer, ctx);
    }

    pub(super) fn navigate_native_page(
        &mut self,
        binding: RuntimeBinding,
        page: Rc<BrowserPage>,
        url: &str,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.native.navigation.tasks.remove(&binding);
        self.native.navigation.latest.remove(&binding);
        self.native.navigation.pending.remove(&binding);
        self.native
            .navigation
            .order
            .retain(|queued| queued != &binding);
        self.native.navigation.document_errors.remove(&binding);
        let observer = page
            .navigate_observed(url)
            .map_err(|error| error.to_string())?;
        self.subscribe_native_navigation(binding, observer, ctx);
        Ok(())
    }

    fn subscribe_native_navigation(
        &mut self,
        binding: RuntimeBinding,
        mut observer: BrowserNavigationObserver,
        ctx: &mut ModelContext<Self>,
    ) {
        let app = ctx.weak_app();
        let coordinator = ctx.handle();
        let identity = binding.clone();
        let task = ctx.foreground_executor().spawn(async move {
            while let Some(event) = observer.next().await {
                let Some(mut app) = app.upgrade() else { break };
                let binding = identity.clone();
                let new_windows = observer.take_new_windows();
                let accepted = app.update(|ctx| {
                    coordinator.upgrade(ctx).is_some_and(|handle| {
                        handle.update(ctx, |coordinator, ctx| {
                            let tab = binding.tab_id();
                            coordinator
                                .native
                                .navigation
                                .new_windows
                                .extend(new_windows.into_iter().map(|address| (tab, address)));
                            coordinator.receive_native_navigation(binding, event, ctx)
                        })
                    })
                });
                if !accepted {
                    break;
                }
            }
        });
        self.native.navigation.tasks.insert(binding, task);
    }

    fn receive_native_navigation(
        &mut self,
        binding: RuntimeBinding,
        event: Result<BrowserNavigationState, String>,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let current = self.project_is_live(binding.tab_id(), ctx).is_ok()
            && self
                .model()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(&binding));
        if !current {
            return false;
        }
        if event.as_ref().is_ok_and(|state| state.close_requested) {
            if self.is_saving_metadata() {
                if !self.native.navigation.close_requests.contains(&binding) {
                    self.native.navigation.close_requests.push_back(binding);
                }
                return true;
            }
            self.close_requesting_tab(binding.tab_id(), ctx);
            return false;
        }
        match event.as_ref().ok().and_then(|state| state.failure) {
            Some(BrowserProcessFailure::Browser) => {
                self.recover_browser_process(ctx);
                return false;
            }
            Some(BrowserProcessFailure::Renderer) => self.recover_page(&binding, ctx),
            None => {}
        }
        if let Ok(document) = &event {
            let previous = self
                .native
                .navigation
                .latest
                .get(&binding)
                .and_then(|event| event.as_ref().ok())
                .map(|state| state.document_revision);
            if self.native_document_is_publishable(&binding, document)
                && previous != Some(document.document_revision)
            {
                self.queue_native_document(binding.clone(), document.clone());
            }
        }
        self.native.navigation.latest.insert(binding, event);
        self.flush_document_updates(ctx);
        ctx.notify();
        true
    }

    /// The new windows asked for by the pages of `tabs`, with the tab that asked.
    pub(crate) fn take_new_windows(
        &mut self,
        tabs: &HashSet<BrowserTabId>,
    ) -> Vec<(BrowserTabId, String)> {
        let (taken, kept) = std::mem::take(&mut self.native.navigation.new_windows)
            .into_iter()
            .partition(|(tab, _)| tabs.contains(tab));
        self.native.navigation.new_windows = kept;
        taken
    }

    fn close_requesting_tab(&mut self, tab: BrowserTabId, ctx: &mut ModelContext<Self>) {
        if let Err(error) = self.close_project_tab(tab, ctx) {
            log::warn!("Browser page asked to close, but its tab could not close: {error}");
            self.resume_native_observation(tab, ctx);
        }
    }

    /// Observes a page that stays open after asking to close. A new observer is needed because the
    /// old one keeps reporting the request with every later event.
    pub(super) fn resume_native_observation(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) {
        let Some((binding, page)) = self.native_page(tab, ctx) else {
            return;
        };
        self.native.navigation.tasks.remove(&binding);
        self.native.navigation.latest.remove(&binding);
        self.observe_native_navigation(binding, page, ctx);
    }

    fn queue_native_document(&mut self, binding: RuntimeBinding, document: BrowserNavigationState) {
        if !self.native.navigation.pending.contains_key(&binding) {
            self.native.navigation.order.push_back(binding.clone());
        }
        self.native.navigation.pending.insert(binding, document);
    }

    fn native_document_is_publishable(
        &self,
        binding: &RuntimeBinding,
        document: &BrowserNavigationState,
    ) -> bool {
        // Extension panels belong to a page of this run; a restored one would point at no tab.
        if document.url.starts_with("chrome-extension://") {
            return false;
        }
        let placeholder = document.source_revision == 0
            && document.url == "about:blank"
            && self.model().is_ok_and(|model| {
                model
                    .tab_context(binding.tab_id())
                    .is_ok_and(|(_, tab)| tab.url.as_str() != "about:blank")
            });
        document.document_revision > 0 && !placeholder
    }

    pub fn native_document_error(&self, tab: BrowserTabId) -> Option<&str> {
        let binding = self.model().ok()?.runtime_binding(tab)?;
        self.native
            .navigation
            .document_errors
            .get(binding)
            .map(String::as_str)
    }

    pub fn retry_native_document(
        &mut self,
        tab: BrowserTabId,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.project_is_live(tab, ctx)?;
        if !self.can_save() {
            return Err("Browser persistence is unavailable or busy".into());
        }
        let binding = self
            .model()
            .map_err(str::to_owned)?
            .runtime_binding(tab)
            .cloned()
            .ok_or("Browser controller is unavailable")?;
        let document = self
            .native
            .navigation
            .latest
            .get(&binding)
            .and_then(|event| event.as_ref().ok())
            .cloned()
            .filter(|state| self.native_document_is_publishable(&binding, state))
            .ok_or("Browser document has not been observed")?;
        self.queue_native_document(binding, document);
        self.flush_document_updates(ctx);
        Ok(())
    }

    fn flush_close_requests(&mut self, ctx: &mut ModelContext<Self>) {
        while !self.is_saving_metadata() {
            let Some(binding) = self.native.navigation.close_requests.pop_front() else {
                break;
            };
            if self
                .model()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(&binding))
            {
                self.close_requesting_tab(binding.tab_id(), ctx);
            }
        }
    }

    pub(super) fn flush_document_updates(&mut self, ctx: &mut ModelContext<Self>) {
        self.flush_close_requests(ctx);
        while self.can_save() {
            let Some(binding) = self.native.navigation.order.pop_front() else {
                break;
            };
            let Some(document) = self.native.navigation.pending.remove(&binding) else {
                continue;
            };
            if self.project_is_live(binding.tab_id(), ctx).is_err()
                || self
                    .model()
                    .is_ok_and(|model| model.runtime_binding(binding.tab_id()) != Some(&binding))
            {
                continue;
            }
            let plan = self.model().map_err(str::to_owned).and_then(|model| {
                model
                    .prepare_document_update(&binding, &document.url, document.title)
                    .map_err(|error| error.to_string())
            });
            let result = match plan {
                Ok(Some(plan)) => self.persist_native_document(plan, ctx).map(|_pending| ()),
                Ok(None) => {
                    self.native.navigation.document_errors.remove(&binding);
                    Ok(())
                }
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                self.native
                    .navigation
                    .document_errors
                    .insert(binding, error);
            }
        }
    }

    pub(super) fn complete_native_document(
        &mut self,
        binding: RuntimeBinding,
        result: Result<(), String>,
    ) {
        match result {
            Ok(()) => {
                self.native.navigation.document_errors.remove(&binding);
            }
            Err(error) => {
                if self
                    .model()
                    .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(&binding))
                {
                    self.native
                        .navigation
                        .document_errors
                        .insert(binding, error);
                }
            }
        }
    }

    pub(super) fn prune_navigation_observers(&mut self) {
        let state = &self.state;
        self.native.navigation.tasks.retain(|binding, _task| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
        self.native.navigation.latest.retain(|binding, _event| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
        self.native.navigation.pending.retain(|binding, _| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
        self.native.navigation.order.retain(|binding| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
        self.native.navigation.close_requests.retain(|binding| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
        self.native.navigation.document_errors.retain(|binding, _| {
            state
                .as_ref()
                .is_ok_and(|model| model.runtime_binding(binding.tab_id()) == Some(binding))
        });
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
