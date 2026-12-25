use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use instant::Instant;
use pathfinder_color::ColorU;
use project_browser::{BrowserTabId, ProjectId, RuntimeAttachment, RuntimeBinding, RuntimeCommand};
use warpui::r#async::Timer;
use warpui::r#async::executor::ForegroundTask;
use warpui::geometry::rect::RectF;
use warpui::windowing::winit::browser::{
    BrowserHosting, BrowserPage, NativeBrowserRuntime, NativePageOutcome,
};
use warpui::{AppContext, ModelContext, ModelHandle, SingletonEntity, WindowId};

use super::extensions::BrowserExtension;
use super::{BrowserCoordinator, BrowserNavigationAction};
use crate::appearance::Appearance;
use crate::local_workspace::model::WorkspaceModel;

#[path = "controls.rs"]
mod controls;
#[path = "events.rs"]
mod events;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "operations.rs"]
mod operations;

/// Folder holding the browser profile and the unpacked extensions it loads.
pub(super) fn browser_data_dir() -> PathBuf {
    warp_core::paths::secure_state_dir()
        .unwrap_or_else(warp_core::paths::state_dir)
        .join("browser")
}

/// Loopback DevTools port picked when the browser starts, so agents can drive the project browser through the
/// Kikito MCP server.
const AGENT_DEVTOOLS_PORT: u16 = 0;

#[derive(Default)]
pub(super) struct NativeState {
    navigation: events::NavigationState,
    runtime: Option<NativeBrowserRuntime>,
    pending: HashMap<RuntimeAttachment, ForegroundTask>,
    /// Shown pages kept off screen until their first frame.
    revealing: HashMap<RuntimeBinding, ForegroundTask>,
    cancelled: HashSet<RuntimeAttachment>,
    errors: HashMap<BrowserTabId, String>,
    cleanup_error: Option<String>,
    workspace: Option<ModelHandle<WorkspaceModel>>,
    trusted_catalog: bool,
    projects: Option<HashSet<u64>>,
    /// When each live page was last hidden.
    hidden_since: HashMap<RuntimeBinding, Instant>,
    /// Pages asked to suspend since they were last shown, with the request still in flight.
    suspensions: HashMap<RuntimeBinding, Option<ForegroundTask>>,
    /// When the next lifecycle pass is scheduled.
    lifecycle_due: Option<Instant>,
    /// Extension panel tabs and the tab each belongs to. A panel means nothing to the next run, so
    /// it is left out of what is saved.
    panels: HashMap<BrowserTabId, BrowserTabId>,
    /// Kept by tab because the page itself is released while hidden and forgets it.
    muted: HashSet<BrowserTabId>,
    /// Until when the pages agents work on keep running off screen.
    awake: HashMap<BrowserTabId, Instant>,
    /// When each page last lost its process.
    page_crashes: HashMap<BrowserTabId, Instant>,
    browser_crash: Option<Instant>,
}

/// A process that dies again this soon would keep dying, so only the user brings it back.
const CRASH_LOOP: Duration = Duration::from_secs(30);

fn may_recover(last_crash: Option<Instant>, now: Instant) -> bool {
    last_crash.is_none_or(|last| now.saturating_duration_since(last) >= CRASH_LOOP)
}

/// The browser pane fills its content area with the theme background, so pages match it.
fn page_background(ctx: &warpui::AppContext) -> ColorU {
    Appearance::as_ref(ctx).theme().background().into_solid()
}

impl BrowserCoordinator {
    pub(crate) fn observe_workspace(
        &mut self,
        workspace: ModelHandle<WorkspaceModel>,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.native.workspace.is_some() {
            return;
        }
        self.native.trusted_catalog =
            workspace.read(ctx, |model, _| model.status_error().is_none());
        ctx.observe(&workspace, |coordinator, _, ctx| {
            coordinator.reconcile_native_projects(ctx)
        });
        self.native.workspace = Some(workspace);
        self.reconcile_native_projects(ctx);
    }

    fn project_is_live(&self, tab: BrowserTabId, ctx: &warpui::AppContext) -> Result<(), String> {
        let (owner, _) = self
            .model()
            .map_err(str::to_owned)?
            .tab_context(tab)
            .map_err(|error| error.to_string())?;
        self.ensure_project_live(owner.project_id, ctx)
    }

    fn ensure_project_live(
        &self,
        project: ProjectId,
        ctx: &warpui::AppContext,
    ) -> Result<(), String> {
        if !self.native.trusted_catalog {
            return Err("Local project catalog is unavailable".into());
        }
        let workspace = self
            .native
            .workspace
            .as_ref()
            .ok_or("Local project catalog is unavailable")?;
        if !workspace.read(ctx, |model, _| model.project(project.get()).is_some()) {
            return Err("Browser project no longer exists".into());
        }
        Ok(())
    }

    pub fn request_native_page(
        &mut self,
        tab: BrowserTabId,
        window: WindowId,
        bounds: RectF,
        ctx: &mut ModelContext<Self>,
    ) -> Result<RuntimeAttachment, String> {
        self.project_is_live(tab, ctx)?;
        if self.pending_tab == Some(tab)
            || self
                .native
                .pending
                .keys()
                .any(|ticket| ticket.tab_id() == tab)
        {
            return Err("Browser metadata or controller creation is still pending".into());
        }

        if self.writer.is_none() {
            return Err("Browser persistence writer is unavailable".into());
        }
        let parent = ctx
            .windows()
            .platform_window(window)
            .ok_or("Browser parent window no longer exists")?;
        let native = self.native.runtime.get_or_insert_with(|| {
            let profile = browser_data_dir().join("profile");
            NativeBrowserRuntime::with_debug_port(profile, Some(AGENT_DEVTOOLS_PORT))
        });
        native.set_page_background(page_background(ctx));
        let model = self.state.as_mut().map_err(|error| error.to_owned())?;
        let (ticket, future) =
            native.prepare_page(model, tab, parent, bounds, BrowserHosting::Composed)?;
        let app = ctx.weak_app();
        let coordinator = ctx.handle();
        let task = ctx.foreground_executor().spawn(async move {
            let outcome = future.await;
            if let Some(mut app) = app.upgrade() {
                app.update(move |ctx| {
                    if let Some(handle) = coordinator.upgrade(ctx) {
                        handle.update(ctx, move |coordinator, ctx| {
                            coordinator.complete_native_page(outcome, ctx)
                        });
                    }
                });
            }
        });
        self.native.pending.insert(ticket, task);
        self.native.errors.remove(&tab);
        ctx.notify();
        Ok(ticket)
    }

    /// Puts a shown page on screen once it has painted, then redraws so the pane uncovers it.
    pub(crate) fn reveal_native_page(
        &mut self,
        binding: RuntimeBinding,
        page: Rc<BrowserPage>,
        ctx: &mut ModelContext<Self>,
    ) {
        if !page.awaits_first_frame() || self.native.revealing.contains_key(&binding) {
            return;
        }
        let app = ctx.weak_app();
        let coordinator = ctx.handle();
        let identity = binding.clone();
        let task = ctx.foreground_executor().spawn(async move {
            if let Err(error) = page.reveal_after_first_frame().await {
                log::warn!("Browser page reveal failed: {error:#}");
            }
            drop(page);
            if let Some(mut app) = app.upgrade() {
                app.update(move |ctx| {
                    if let Some(handle) = coordinator.upgrade(ctx) {
                        handle.update(ctx, move |coordinator, ctx| {
                            coordinator.native.revealing.remove(&identity);
                            ctx.notify();
                        });
                    }
                });
            }
        });
        self.native.revealing.insert(binding, task);
    }

    /// Shows an extension's panel page in the page of `tab`, tied to the page of `anchor`. Returns
    /// the page it was opened in, or `None` while either page does not exist yet.
    pub(super) fn open_extension_panel(
        &mut self,
        tab: BrowserTabId,
        anchor: BrowserTabId,
        extension: &BrowserExtension,
        ctx: &mut ModelContext<Self>,
    ) -> Option<RuntimeBinding> {
        let (binding, page) = self.native_page(tab, ctx)?;
        let (anchor, _) = self.native_page(anchor, ctx)?;
        let BrowserExtension { id, panel, .. } = extension.clone();
        ctx.foreground_executor()
            .spawn(async move {
                if let Err(error) = page
                    .open_extension_panel(&id, &panel, anchor.target_id())
                    .await
                {
                    log::warn!("Browser extension panel failed to open: {error:#}");
                }
            })
            .detach();
        Some(binding)
    }

    /// Keeps the frames WebView2 shows before content arrives in the current theme.
    pub(crate) fn sync_native_page_background(&mut self, ctx: &mut ModelContext<Self>) {
        let background = page_background(ctx);
        if let Some(runtime) = &mut self.native.runtime {
            runtime.set_page_background(background);
        }
    }

    fn complete_native_page(&mut self, outcome: NativePageOutcome, ctx: &mut ModelContext<Self>) {
        let ticket = outcome.attachment();
        let cancelled = self.native.cancelled.remove(&ticket);
        if let Some(task) = self.native.pending.remove(&ticket) {
            task.detach();
        }
        let live = self.project_is_live(ticket.tab_id(), ctx).is_ok();
        if let Ok(model) = &mut self.state {
            if !live {
                model.cancel_runtime_attachment(ticket);
            }
            if let Some(runtime) = &mut self.native.runtime {
                let result = runtime.complete_page(model, outcome);
                if live && !cancelled {
                    match result {
                        Ok(_) => {
                            self.native.errors.remove(&ticket.tab_id());
                        }
                        Err(error) => {
                            self.native.errors.insert(ticket.tab_id(), error);
                        }
                    }
                }
            }
        }
        self.collect_retired_pages();
        if live
            && !cancelled
            && let Some((binding, page)) = self.native_page(ticket.tab_id(), ctx)
        {
            if self.is_tab_muted(ticket.tab_id())
                && let Err(error) = page.set_muted(true)
            {
                log::warn!("Browser page could not be muted: {error:#}");
            }
            self.observe_native_navigation(binding, page, ctx);
        }
        // A page completed after its pane went away is never shown, so nothing else hides it.
        self.native_pages_hidden(ctx);
        ctx.notify();
    }

    /// Records which pages were just hidden or shown and schedules their suspension or release.
    pub(crate) fn native_pages_hidden(&mut self, ctx: &mut ModelContext<Self>) {
        let now = Instant::now();
        self.observe_page_visibility(now);
        if !self.native.hidden_since.is_empty() {
            self.schedule_page_lifecycle(now, lifecycle::SUSPEND_AFTER, ctx);
        }
    }

    fn observe_page_visibility(&mut self, now: Instant) {
        let native = &mut self.native;
        let (Some(runtime), Ok(model)) = (&native.runtime, &self.state) else {
            native.hidden_since.clear();
            native.suspensions.clear();
            return;
        };
        let mut live = HashSet::new();
        for (binding, page) in runtime.live_pages() {
            if model.runtime_binding(binding.tab_id()) != Some(binding) || page.is_closed() {
                continue;
            }
            live.insert(binding);
            if page.is_visible() || page.awaits_first_frame() || page.is_off_screen() {
                native.hidden_since.remove(binding);
                native.suspensions.remove(binding);
            } else {
                native.hidden_since.entry(binding.clone()).or_insert(now);
            }
        }
        native
            .hidden_since
            .retain(|binding, _| live.contains(binding));
        native
            .suspensions
            .retain(|binding, _| live.contains(binding));
    }

    /// Keeps the page of `tab` running for an agent, even while nothing shows it.
    pub(crate) fn keep_tab_awake(&mut self, tab: BrowserTabId, ctx: &mut ModelContext<Self>) {
        let now = Instant::now();
        self.native.awake.insert(tab, now + lifecycle::AGENT_LEASE);
        self.schedule_page_lifecycle(now, lifecycle::AGENT_LEASE, ctx);
        ctx.notify();
    }

    pub(crate) fn is_tab_awake(&self, tab: BrowserTabId) -> bool {
        self.native
            .awake
            .get(&tab)
            .is_some_and(|until| *until > Instant::now())
    }

    fn end_agent_leases(&mut self, now: Instant, ctx: &AppContext) {
        let ended: Vec<_> = self
            .native
            .awake
            .extract_if(|_, until| *until <= now)
            .map(|(tab, _)| tab)
            .collect();
        for tab in ended {
            if let Some((_, page)) = self.native_page(tab, ctx)
                && page.is_off_screen()
                && let Err(error) = page.set_visible(false)
            {
                log::warn!("Idle agent page could not be hidden: {error:#}");
            }
        }
    }

    fn schedule_page_lifecycle(
        &mut self,
        now: Instant,
        delay: Duration,
        ctx: &mut ModelContext<Self>,
    ) {
        let due = now + delay;
        if self
            .native
            .lifecycle_due
            .is_some_and(|scheduled| scheduled > now && scheduled <= due)
        {
            return;
        }
        self.native.lifecycle_due = Some(due);
        ctx.spawn(Timer::after(delay), |coordinator, _, ctx| {
            if coordinator
                .native
                .lifecycle_due
                .is_some_and(|scheduled| scheduled <= Instant::now())
            {
                coordinator.native.lifecycle_due = None;
            }
            coordinator.run_page_lifecycle(ctx);
        });
    }

    /// Projects whose pages a user is likely to return to soon.
    fn active_browser_projects(&self, ctx: &AppContext) -> HashSet<ProjectId> {
        let mut projects = self
            .native
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.as_ref(ctx).selected_project())
            .and_then(ProjectId::new)
            .into_iter()
            .collect::<HashSet<_>>();
        for window in ctx.window_ids() {
            for view in ctx
                .views_of_type::<super::view::BrowserView>(window)
                .into_iter()
                .flatten()
            {
                let view = view.as_ref(ctx);
                if view.locator().is_some() {
                    projects.insert(view.project());
                }
            }
        }
        projects
    }

    /// Runs only from a timer, outside any view update, because it reads the browser views.
    fn run_page_lifecycle(&mut self, ctx: &mut ModelContext<Self>) {
        let now = Instant::now();
        self.end_agent_leases(now, ctx);
        if let Some(until) = self.native.awake.values().min().copied() {
            self.schedule_page_lifecycle(now, until.saturating_duration_since(now), ctx);
        }
        self.observe_page_visibility(now);
        let active = self.active_browser_projects(ctx);
        let (Some(runtime), Ok(model)) = (&self.native.runtime, &self.state) else {
            return;
        };
        let mut pages = Vec::new();
        let mut snapshots = Vec::new();
        for (binding, page) in runtime.live_pages() {
            let Some(hidden_since) = self.native.hidden_since.get(binding) else {
                continue;
            };
            let tab = binding.tab_id();
            pages.push((binding.clone(), page.clone()));
            snapshots.push(lifecycle::PageSnapshot {
                key: snapshots.len(),
                hidden_for: Some(now.saturating_duration_since(*hidden_since)),
                suspend_requested: self.native.suspensions.contains_key(binding),
                // An agent works on its tabs whichever project the user is looking at.
                project_active: model.tab_context(tab).is_ok_and(|(owner, _)| {
                    owner.terminal_session_id.is_some() || active.contains(&owner.project_id)
                }),
                busy: model.has_agent_lease(tab)
                    || !model.runtime_is_drained(tab)
                    || self.native.navigation.has_unsaved_document(binding)
                    || self.native.revealing.contains_key(binding)
                    || page.is_playing_audio(),
            });
        }
        for (key, action) in lifecycle::plan(&snapshots) {
            let Some((binding, page)) = pages.get(key).cloned() else {
                continue;
            };
            match action {
                lifecycle::PageAction::Suspend => {
                    self.suspend_native_page(binding, page, ctx);
                    if let Some(snapshot) = snapshots.get_mut(key) {
                        snapshot.suspend_requested = true;
                    }
                }
                lifecycle::PageAction::Retire => {
                    self.native.hidden_since.remove(&binding);
                    self.native.suspensions.remove(&binding);
                    if let Some(snapshot) = snapshots.get_mut(key) {
                        snapshot.hidden_for = None;
                    }
                    if let Err(error) = self.retire_native_page(&binding, ctx) {
                        log::warn!("Idle browser page release failed: {error}");
                    }
                }
            }
        }
        if let Some(delay) = lifecycle::next_check(&snapshots) {
            self.schedule_page_lifecycle(now, delay, ctx);
        }
    }

    fn suspend_native_page(
        &mut self,
        binding: RuntimeBinding,
        page: Rc<BrowserPage>,
        ctx: &mut ModelContext<Self>,
    ) {
        let app = ctx.weak_app();
        let coordinator = ctx.handle();
        let identity = binding.clone();
        let task = ctx.foreground_executor().spawn(async move {
            match page.suspend().await {
                Ok(true) => {}
                Ok(false) => log::debug!("Browser page was left running"),
                Err(error) => log::debug!("Browser page suspension failed: {error:#}"),
            }
            drop(page);
            if let Some(mut app) = app.upgrade() {
                app.update(move |ctx| {
                    if let Some(handle) = coordinator.upgrade(ctx) {
                        handle.update(ctx, move |coordinator, _| {
                            if let Some(request) = coordinator.native.suspensions.get_mut(&identity)
                            {
                                *request = None;
                            }
                        });
                    }
                });
            }
        });
        self.native.suspensions.insert(binding, Some(task));
    }

    /// Reloads a page whose process ended, which would otherwise stay blank.
    fn recover_page(&mut self, binding: &RuntimeBinding, ctx: &mut ModelContext<Self>) {
        let now = Instant::now();
        let last = self.native.page_crashes.insert(binding.tab_id(), now);
        if !may_recover(last, now) {
            log::warn!("Browser page crashed again right after a reload; leaving it stopped");
            return;
        }
        let Some((_, page)) = self.native_page(binding.tab_id(), ctx) else {
            return;
        };
        log::warn!("Browser page process ended; reloading the page");
        if let Err(error) = page.reload() {
            log::warn!("Browser page reload after a crash failed: {error:#}");
        }
    }

    /// Lets go of every page of a browser that ended, so shown ones are created again.
    fn recover_browser_process(&mut self, ctx: &mut ModelContext<Self>) {
        let Some(runtime) = self.native.runtime.take() else {
            return;
        };
        let now = Instant::now();
        let recover = may_recover(self.native.browser_crash.replace(now), now);
        log::warn!("Browser process ended; its pages will be created again: {recover}");
        if let Ok(model) = &mut self.state {
            for (binding, _) in runtime.live_pages() {
                model.detach_runtime(binding);
                if !recover {
                    self.native.errors.insert(
                        binding.tab_id(),
                        "O navegador fechou sozinho mais de uma vez.".to_owned(),
                    );
                }
            }
        }
        self.native.revealing.clear();
        self.native.hidden_since.clear();
        self.native.suspensions.clear();
        self.native.cleanup_error = None;
        self.prune_navigation_observers();
        drop(runtime);
        ctx.notify();
    }

    pub fn cancel_native_page(
        &mut self,
        ticket: RuntimeAttachment,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let cancelled = self
            .state
            .as_mut()
            .is_ok_and(|model| model.cancel_runtime_attachment(ticket));
        // WebView2 creation callbacks must finish so a late controller can be explicitly closed.
        if cancelled {
            if self.native.pending.contains_key(&ticket) {
                self.native.cancelled.insert(ticket);
            }
            ctx.notify();
        }
        cancelled
    }

    pub fn native_page(
        &self,
        tab: BrowserTabId,
        ctx: &warpui::AppContext,
    ) -> Option<(RuntimeBinding, Rc<BrowserPage>)> {
        self.project_is_live(tab, ctx).ok()?;
        let binding = self.state.as_ref().ok()?.runtime_binding(tab)?.clone();
        let page = self.native.runtime.as_ref()?.page(&binding)?;
        Some((binding, page))
    }

    pub(crate) fn is_tab_muted(&self, tab: BrowserTabId) -> bool {
        self.native.muted.contains(&tab)
    }

    pub(crate) fn set_tab_muted(
        &mut self,
        tab: BrowserTabId,
        muted: bool,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        self.project_is_live(tab, ctx)?;
        if let Some((_, page)) = self.native_page(tab, ctx) {
            page.set_muted(muted)
                .map_err(|error| format!("{error:#}"))?;
        }
        if muted {
            self.native.muted.insert(tab);
        } else {
            self.native.muted.remove(&tab);
        }
        ctx.notify();
        Ok(())
    }

    pub fn is_native_page_pending(&self, tab: BrowserTabId) -> bool {
        self.native
            .pending
            .keys()
            .any(|ticket| ticket.tab_id() == tab)
    }

    /// Whether the user may type and click in the page right now.
    pub fn human_input_allowed(&self, tab: BrowserTabId) -> bool {
        self.model().is_ok_and(|model| {
            model
                .runtime_binding(tab)
                .is_some_and(|binding| model.authorize_human_input(binding).is_ok())
        })
    }

    pub fn native_page_error(&self, tab: BrowserTabId) -> Option<&str> {
        self.native
            .errors
            .get(&tab)
            .map(String::as_str)
            .or(self.native.cleanup_error.as_deref())
    }

    pub fn retire_native_page(
        &mut self,
        binding: &RuntimeBinding,
        ctx: &mut ModelContext<Self>,
    ) -> Result<(), String> {
        let model = self.state.as_mut().map_err(|error| error.to_owned())?;
        let errors = match &mut self.native.runtime {
            Some(runtime) => runtime.retire_page(model, binding),
            None => {
                model.detach_runtime(binding);
                Vec::new()
            }
        };
        self.prune_navigation_observers();
        ctx.notify();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    pub fn finish_native_command(
        &mut self,
        command: RuntimeCommand,
        ctx: &mut ModelContext<Self>,
    ) -> bool {
        let Ok(model) = &mut self.state else {
            return false;
        };
        let completed = model.finish_runtime_command(command);
        if let Some(runtime) = &mut self.native.runtime {
            let errors = runtime.collect_retired(model);
            self.native.cleanup_error = (!errors.is_empty()).then(|| errors.join("; "));
        }
        self.prune_navigation_observers();
        ctx.notify();
        completed
    }

    fn reconcile_native_projects(&mut self, ctx: &mut ModelContext<Self>) {
        if !self.native.trusted_catalog {
            return;
        }
        let Some(workspace) = &self.native.workspace else {
            return;
        };
        let projects = workspace.read(ctx, |model, _| {
            model
                .projects()
                .map(|project| project.id)
                .collect::<HashSet<_>>()
        });
        if self.native.projects.as_ref() == Some(&projects) {
            return;
        }
        self.native.projects = Some(projects.clone());
        let Ok(model) = &mut self.state else {
            return;
        };
        let obsolete = model
            .snapshot()
            .sessions
            .iter()
            .map(|session| session.owner.project_id)
            .filter(|id| !projects.contains(&id.get()))
            .collect::<HashSet<ProjectId>>();
        for project in obsolete {
            for tab in model.remove_project(project) {
                self.native.errors.remove(&tab);
            }
        }
        if let Some(runtime) = &mut self.native.runtime {
            let errors = runtime.collect_retired(model);
            self.native.cleanup_error = (!errors.is_empty()).then(|| errors.join("; "));
        }
        self.prune_navigation_observers();
        ctx.notify();
    }
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
