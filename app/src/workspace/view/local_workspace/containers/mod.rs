//! The project's "Containers" side panel: local Docker containers by project, their actions and
//! a live log of the selected one.

mod detail;
mod menu;
mod render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt as _;
use instant::Instant;
use pathfinder_geometry::vector::Vector2F;
use settings::Setting as _;
use warp_errors::report_if_error;
use warpui::r#async::{SpawnedFutureHandle, SpawnedLocalStream, Timer};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::units::Pixels;
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::appearance::Appearance;
use crate::containers::docker::{
    self, ContainerAction, ContainerDetails, ContainerStats, DockerError, DockerStatus,
};
use crate::containers::{
    COMPOSE_FILES, ContainerLinks, ContainerRow, ContainerSummary, ContainersSettings, FailureKind,
    LOG_BUFFER_LINES, LOG_QUICK_END, ProjectRef, Scope, automatic_project, classify_failure,
    container_holding_port, filter_log_lines, format_log_line, log_retry_delay, port_of_address,
    resolve_project,
};
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::{ProjectId, WorkspaceModel, normalize_path_key};
use crate::workspace::action::WorkspaceAction;

/// How often the open panel asks Docker for the container list.
const POLL_INTERVAL: Duration = Duration::from_secs(4);
/// Lines of history `docker logs` replays before following.
const LOG_TAIL: usize = 300;
/// Log lines sent to the agent by "Enviar para o chat".
const CHAT_LOG_LINES: usize = 60;
const INSTALL_GUIDE_URL: &str = "https://docs.docker.com/desktop/";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DetailTab {
    Logs,
    Terminal,
    Environment,
    Ports,
    Resources,
    Health,
}

impl DetailTab {
    const ALL: [DetailTab; 6] = [
        DetailTab::Logs,
        DetailTab::Terminal,
        DetailTab::Environment,
        DetailTab::Ports,
        DetailTab::Resources,
        DetailTab::Health,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Logs => "Logs",
            Self::Terminal => "Terminal",
            Self::Environment => "Ambiente",
            Self::Ports => "Portas e volumes",
            Self::Resources => "Recursos",
            Self::Health => "Saúde",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ContainersAction {
    Close,
    Refresh,
    SetScope(Scope),
    Select(String),
    OpenDetail(String),
    CloseDetail,
    SetDetailTab(DetailTab),
    Apply {
        action: ContainerAction,
        id: String,
    },
    RequestRemove(String),
    ConfirmRemove,
    CancelRemove,
    StartAll,
    StopAll,
    Link(String),
    Unlink(String),
    ToggleErrorsOnly,
    ToggleFollow,
    SendLogsToChat,
    CopyLogs,
    StartDockerDesktop,
    OpenInstallGuide,
    ComposeUp,
    StopHolderAndStart {
        holder: String,
        id: String,
    },
    DismissFailure(String),
    ToggleSecret(String),
    Copy(String),
    OpenShell(String),
    RefreshStats,
    /// Opens a container's menu at this offset from its card's top-left corner.
    OpenMenu {
        id: String,
        offset: Vector2F,
    },
    CloseMenu,
}

/// A failed action shown on the container's card until dismissed or retried.
#[derive(Clone, Debug)]
pub(crate) struct Failure {
    pub message: String,
    /// The other container publishing the port this one needs: (id, name).
    pub port_holder: Option<(String, String)>,
}

pub(crate) struct DetailState {
    pub id: String,
    pub tab: DetailTab,
    pub details: Option<Result<ContainerDetails, String>>,
    pub stats: Option<Result<ContainerStats, String>>,
    pub revealed: HashSet<String>,
}

/// Compose file found in the selected project's folder.
#[derive(Clone, Debug)]
pub(crate) struct ComposeProbe {
    pub project: ProjectId,
    pub file: Option<PathBuf>,
}

pub(crate) struct ContainersPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    docker: DockerStatus,
    containers: Vec<ContainerSummary>,
    loaded: bool,
    scope: Scope,
    selected: Option<String>,
    detail: Option<DetailState>,
    pending: HashMap<String, ContainerAction>,
    failures: HashMap<String, Failure>,
    confirm_remove: Option<String>,
    /// Container whose menu is open, and the menu's offset from its card.
    menu: Option<(String, Vector2F)>,
    compose_busy: bool,
    compose: Option<ComposeProbe>,
    notice: Option<String>,
    filter_input: ViewHandle<EditorView>,
    filter: String,
    log_filter_input: ViewHandle<EditorView>,
    log_filter: String,
    errors_only: bool,
    follow: bool,
    logs: VecDeque<String>,
    logs_for: Option<String>,
    logs_ended: bool,
    /// Times in a row the focused container's logs ended right after they were opened.
    log_quick_ends: u32,
    log_retry_at: Option<Instant>,
    log_generation: u64,
    log_task: Option<SpawnedFutureHandle>,
    log_stream: Option<SpawnedLocalStream>,
    refresh_task: Option<SpawnedFutureHandle>,
    poll_task: Option<SpawnedFutureHandle>,
    width: ResizableStateHandle,
    list_scroll: ClippedScrollStateHandle,
    log_scroll: ClippedScrollStateHandle,
    detail_scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl ContainersPanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        ctx.subscribe_to_model(&ContainersSettings::handle(ctx), |_, _, _, ctx| {
            ctx.notify()
        });
        let filter_input = Self::input("Filtrar…", ctx, |me, text, ctx| {
            me.filter = text;
            ctx.notify();
        });
        let log_filter_input = Self::input("Filtrar logs (regex)…", ctx, |me, text, ctx| {
            me.log_filter = text;
            ctx.notify();
        });
        Self {
            workspace_model,
            visible: false,
            docker: DockerStatus::Checking,
            containers: Vec::new(),
            loaded: false,
            scope: Scope::Project,
            selected: None,
            detail: None,
            pending: HashMap::new(),
            failures: HashMap::new(),
            confirm_remove: None,
            menu: None,
            compose_busy: false,
            compose: None,
            notice: None,
            filter_input,
            filter: String::new(),
            log_filter_input,
            log_filter: String::new(),
            errors_only: false,
            follow: true,
            logs: VecDeque::new(),
            logs_for: None,
            logs_ended: false,
            log_quick_ends: 0,
            log_retry_at: None,
            log_generation: 0,
            log_task: None,
            log_stream: None,
            refresh_task: None,
            poll_task: None,
            width: resizable_state_handle(420.),
            list_scroll: ClippedScrollStateHandle::default(),
            log_scroll: ClippedScrollStateHandle::default(),
            detail_scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn input(
        placeholder: &'static str,
        ctx: &mut ViewContext<Self>,
        on_edit: impl Fn(&mut Self, String, &mut ViewContext<Self>) + 'static,
    ) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(11.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(placeholder, ctx)
        });
        ctx.subscribe_to_view(&editor, move |me, editor_view, event, ctx| match event {
            EditorEvent::Edited(_) => {
                let text = editor_view.as_ref(ctx).buffer_text(ctx);
                on_edit(me, text, ctx);
            }
            EditorEvent::Escape => {
                editor_view.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo("", ctx)
                });
                on_edit(me, String::new(), ctx);
            }
            _ => {}
        });
        editor
    }

    /// Starts polling Docker while the panel is shown and stops every background process when
    /// it hides.
    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.menu = None;
        if visible {
            self.refresh(ctx);
            self.probe_compose_file(ctx);
        } else {
            if let Some(task) = self.poll_task.take() {
                task.abort();
            }
            if let Some(task) = self.refresh_task.take() {
                task.abort();
            }
            self.stop_logs();
        }
        ctx.notify();
    }

    pub(crate) fn mouse(&self, kind: &'static str, key: &str) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.to_owned()))
            .or_default()
            .clone()
    }

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let project = self.workspace_model.as_ref(ctx).selected_project();
        if self.compose.as_ref().map(|probe| probe.project) != project {
            self.compose = None;
            if self.visible {
                self.probe_compose_file(ctx);
            }
        }
        self.sync_logs(ctx);
        ctx.notify();
    }

    pub(crate) fn projects(&self, app: &AppContext) -> (Vec<ProjectRef>, Option<ProjectRef>) {
        let model = self.workspace_model.as_ref(app);
        let projects: Vec<ProjectRef> = model
            .projects()
            .map(|project| ProjectRef {
                id: project.id,
                name: project.name.clone(),
                path_key: project.path_key.clone(),
            })
            .collect();
        let selected = model
            .selected_project()
            .and_then(|id| projects.iter().find(|project| project.id == id).cloned());
        (projects, selected)
    }

    fn working_dir_key(container: &ContainerSummary) -> Option<String> {
        container
            .compose_working_dir
            .as_deref()
            .and_then(|dir| normalize_path_key(dir).ok())
    }

    pub(crate) fn rows(&self, projects: &[ProjectRef], app: &AppContext) -> Vec<ContainerRow> {
        let links = &*ContainersSettings::as_ref(app).project_links;
        self.containers
            .iter()
            .map(|container| ContainerRow {
                project: resolve_project(
                    container,
                    Self::working_dir_key(container).as_deref(),
                    links,
                    projects,
                ),
                container: container.clone(),
            })
            .collect()
    }

    fn container(&self, id: &str) -> Option<&ContainerSummary> {
        self.containers.iter().find(|container| container.id == id)
    }

    /// The container whose logs the panel shows: the detail's, else the selected one if it is
    /// still listed, else the first of the current scope.
    pub(crate) fn focused_container(&self, app: &AppContext) -> Option<&ContainerSummary> {
        if let Some(detail) = &self.detail {
            return self.container(&detail.id);
        }
        if let Some(selected) = self.selected.as_deref().and_then(|id| self.container(id)) {
            return Some(selected);
        }
        let (projects, selected_project) = self.projects(app);
        let rows = self.rows(&projects, app);
        let groups = crate::containers::group_rows(
            &rows,
            self.scope,
            selected_project.as_ref(),
            &projects,
            &self.filter,
        );
        let first = groups.first()?.rows.first()?.container.id.clone();
        self.container(&first)
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        if self.refresh_task.is_some() {
            return;
        }
        if let Some(task) = self.poll_task.take() {
            task.abort();
        }
        self.refresh_task = Some(ctx.spawn(
            async {
                match docker::list().await {
                    Ok(containers) => (DockerStatus::Running, Some(containers)),
                    Err(DockerError::NotInstalled) => (DockerStatus::NotInstalled, None),
                    Err(DockerError::Failed { .. } | DockerError::InvalidOutput) => {
                        (docker::probe().await, None)
                    }
                }
            },
            |me, (status, containers), ctx| {
                me.refresh_task = None;
                me.apply_refresh(status, containers, ctx);
                me.schedule_poll(ctx);
            },
        ));
    }

    fn apply_refresh(
        &mut self,
        status: DockerStatus,
        containers: Option<Vec<ContainerSummary>>,
        ctx: &mut ViewContext<Self>,
    ) {
        if status == DockerStatus::Running {
            self.notice = None;
        }
        self.docker = status;
        self.loaded = true;
        match containers {
            Some(containers) => {
                let ids: HashSet<&str> = containers.iter().map(|c| c.id.as_str()).collect();
                self.failures.retain(|id, _| ids.contains(id.as_str()));
                if self
                    .detail
                    .as_ref()
                    .is_some_and(|detail| !ids.contains(detail.id.as_str()))
                {
                    self.detail = None;
                }
                if self
                    .selected
                    .as_deref()
                    .is_some_and(|selected| !ids.contains(selected))
                {
                    self.selected = None;
                }
                self.containers = containers;
            }
            None => self.containers.clear(),
        }
        self.sync_logs(ctx);
        ctx.notify();
    }

    fn schedule_poll(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.visible {
            return;
        }
        self.poll_task = Some(ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| {
            me.poll_task = None;
            if me.visible {
                me.refresh(ctx);
            }
        }));
    }

    fn probe_compose_file(&mut self, ctx: &mut ViewContext<Self>) {
        let model = self.workspace_model.as_ref(ctx);
        let Some(project) = model.selected_project().and_then(|id| model.project(id)) else {
            return;
        };
        let project_id = project.id;
        let folder = PathBuf::from(&project.path);
        ctx.spawn(
            async move {
                for name in COMPOSE_FILES {
                    let candidate = folder.join(name);
                    if async_fs::metadata(&candidate)
                        .await
                        .is_ok_and(|metadata| metadata.is_file())
                    {
                        return Some(candidate);
                    }
                }
                None
            },
            move |me, file, ctx| {
                if me.workspace_model.as_ref(ctx).selected_project() == Some(project_id) {
                    me.compose = Some(ComposeProbe {
                        project: project_id,
                        file,
                    });
                    ctx.notify();
                }
            },
        );
    }

    fn stop_logs(&mut self) {
        if let Some(task) = self.log_task.take() {
            task.abort();
        }
        self.log_stream = None;
        self.logs_for = None;
        self.log_generation += 1;
    }

    /// Follows the logs of [`Self::focused_container`], restarting when it changes or when a
    /// stopped container comes back up. Logs that cannot be read are retried with growing delays.
    fn sync_logs(&mut self, ctx: &mut ViewContext<Self>) {
        if !self.visible || self.docker != DockerStatus::Running {
            self.stop_logs();
            return;
        }
        let Some((id, active)) = self
            .focused_container(ctx)
            .map(|container| (container.id.clone(), container.state.is_active()))
        else {
            self.stop_logs();
            self.logs.clear();
            return;
        };
        let same = self.logs_for.as_deref() == Some(id.as_str());
        if !same || !active {
            self.log_quick_ends = 0;
            self.log_retry_at = None;
        }
        let waiting = self
            .log_retry_at
            .is_some_and(|retry_at| Instant::now() < retry_at);
        if same && (!self.logs_ended || !active || waiting) {
            return;
        }
        self.stop_logs();
        self.logs.clear();
        self.logs_ended = false;
        self.logs_for = Some(id.clone());
        if !same {
            self.follow = true;
        }
        let started = Instant::now();
        let generation = self.log_generation;
        let (sender, receiver) = async_channel::unbounded();
        self.log_task = Some(ctx.spawn(
            docker::follow_logs(id, LOG_TAIL, sender),
            move |me, result, ctx| {
                if me.log_generation != generation {
                    return;
                }
                me.log_task = None;
                me.logs_ended = true;
                me.log_quick_ends = if active && started.elapsed() < LOG_QUICK_END {
                    me.log_quick_ends.saturating_add(1)
                } else {
                    0
                };
                me.log_retry_at = Some(Instant::now() + log_retry_delay(me.log_quick_ends));
                if let Err(error) = result {
                    me.logs.push_back(format!("[kikito] {}", error.message()));
                }
                ctx.notify();
            },
        ));
        self.log_stream = Some(ctx.spawn_stream_local(
            receiver.ready_chunks(256),
            move |me, lines: Vec<String>, ctx| {
                if me.log_generation != generation {
                    return;
                }
                let local = chrono::Local;
                me.logs
                    .extend(lines.iter().map(|line| format_log_line(line, &local)));
                while me.logs.len() > LOG_BUFFER_LINES {
                    me.logs.pop_front();
                }
                if me.follow {
                    me.log_scroll.scroll_to(Pixels::new(f32::MAX / 4.));
                }
                ctx.notify();
            },
            |_, _| {},
        ));
    }

    pub(crate) fn visible_log_lines(&self) -> Vec<&str> {
        filter_log_lines(self.logs.iter(), &self.log_filter, self.errors_only)
    }

    fn update_links(&self, ctx: &mut ViewContext<Self>, change: impl FnOnce(&mut ContainerLinks)) {
        ContainersSettings::handle(ctx).update(ctx, |settings, ctx| {
            let mut links = (*settings.project_links).clone();
            change(&mut links);
            if links != *settings.project_links {
                report_if_error!(settings.project_links.set_value(links, ctx));
            }
        });
    }

    fn link(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(container) = self.container(id).cloned() else {
            return;
        };
        let (projects, selected) = self.projects(ctx);
        let Some(selected) = selected else {
            return;
        };
        let automatic = automatic_project(
            &container,
            Self::working_dir_key(&container).as_deref(),
            &projects,
        );
        self.update_links(ctx, |links| {
            if automatic.map(|(project, _)| project) == Some(selected.id) {
                links.remove(&container.name);
            } else {
                links.set(&container.name, Some(selected.id));
            }
        });
        self.selected = Some(container.id);
        self.scope = Scope::Project;
        ctx.notify();
    }

    fn unlink(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some(container) = self.container(id).cloned() else {
            return;
        };
        let (projects, _) = self.projects(ctx);
        let automatic = automatic_project(
            &container,
            Self::working_dir_key(&container).as_deref(),
            &projects,
        );
        self.update_links(ctx, |links| {
            if automatic.is_some() {
                links.set(&container.name, None);
            } else {
                links.remove(&container.name);
            }
        });
        if self
            .detail
            .as_ref()
            .is_some_and(|detail| detail.id == container.id)
            && self.scope == Scope::Project
        {
            self.detail = None;
        }
        ctx.notify();
    }

    fn apply(&mut self, action: ContainerAction, ids: Vec<String>, ctx: &mut ViewContext<Self>) {
        let ids: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.pending.contains_key(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.pending.insert(id.clone(), action);
            self.failures.remove(id);
        }
        ctx.notify();
        let batch = ids.clone();
        ctx.spawn(
            async move {
                // One process per container, so a port conflict on one doesn't hide the rest.
                let mut results = Vec::new();
                for id in batch {
                    let result = docker::apply(action, vec![id.clone()]).await;
                    results.push((id, result));
                }
                results
            },
            move |me, results, ctx| {
                for (id, result) in results {
                    me.pending.remove(&id);
                    if let Err(error) = result {
                        me.record_failure(&id, &error, ctx);
                    }
                }
                if action == ContainerAction::Remove {
                    if me
                        .detail
                        .as_ref()
                        .is_some_and(|detail| ids.contains(&detail.id))
                    {
                        me.detail = None;
                    }
                    if me
                        .selected
                        .as_ref()
                        .is_some_and(|selected| ids.contains(selected))
                    {
                        me.selected = None;
                    }
                }
                me.refresh_now(ctx);
                ctx.notify();
            },
        );
    }

    fn record_failure(&mut self, id: &str, error: &DockerError, ctx: &mut ViewContext<Self>) {
        let (port, port_holder) = match error {
            DockerError::Failed { stderr } => match classify_failure(stderr) {
                FailureKind::PortInUse(address) => {
                    let (projects, _) = self.projects(ctx);
                    let rows = self.rows(&projects, ctx);
                    let holder = container_holding_port(&rows, port_of_address(&address), id)
                        .map(|row| (row.container.id.clone(), row.container.name.clone()));
                    (Some(address), holder)
                }
                FailureKind::NoSuchContainer
                | FailureKind::DaemonUnavailable
                | FailureKind::Other => (None, None),
            },
            DockerError::NotInstalled | DockerError::InvalidOutput => (None, None),
        };
        let message = match (&port, &port_holder) {
            (Some(port), Some((_, holder))) => {
                format!("A porta {port} já está em uso pelo container {holder}.")
            }
            (Some(port), None) => format!("A porta {port} já está em uso por outro programa."),
            (None, _) => error.message(),
        };
        self.failures.insert(
            id.to_owned(),
            Failure {
                message,
                port_holder,
            },
        );
    }

    /// Refreshes right away, dropping the wait for the next poll.
    fn refresh_now(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(task) = self.refresh_task.take() {
            task.abort();
        }
        self.refresh(ctx);
    }

    /// Ids of the containers in the current scope and filter.
    fn scoped_ids(
        &self,
        app: &AppContext,
        include: impl Fn(&ContainerSummary) -> bool,
    ) -> Vec<String> {
        let (projects, selected) = self.projects(app);
        let rows = self.rows(&projects, app);
        crate::containers::group_rows(
            &rows,
            self.scope,
            selected.as_ref(),
            &projects,
            &self.filter,
        )
        .into_iter()
        .flat_map(|group| group.rows)
        .filter(|row| include(&row.container))
        .map(|row| row.container.id)
        .collect()
    }

    fn load_detail(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(id) = self.detail.as_ref().map(|detail| detail.id.clone()) else {
            return;
        };
        let target = id.clone();
        ctx.spawn(docker::inspect(id), move |me, result, ctx| {
            if let Some(detail) = me.detail.as_mut().filter(|detail| detail.id == target) {
                detail.details = Some(result.map_err(|error| error.message()));
                ctx.notify();
            }
        });
    }

    fn load_stats(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(detail) = self.detail.as_mut() else {
            return;
        };
        detail.stats = None;
        let id = detail.id.clone();
        let target = id.clone();
        ctx.spawn(docker::stats(id), move |me, result, ctx| {
            if let Some(detail) = me.detail.as_mut().filter(|detail| detail.id == target) {
                detail.stats = Some(result.map_err(|error| error.message()));
                ctx.notify();
            }
        });
        ctx.notify();
    }

    fn chat_excerpt(&self, app: &AppContext) -> Option<String> {
        let container = self.focused_container(app)?;
        let lines = self.visible_log_lines();
        let excerpt = lines[lines.len().saturating_sub(CHAT_LOG_LINES)..].join("\n");
        Some(format!(
            "Logs do container {} ({}, {}):\n```\n{excerpt}\n```\n",
            container.name,
            container.image,
            crate::containers::status_label(container.state, &container.status),
        ))
    }

    fn handle(&mut self, action: &ContainersAction, ctx: &mut ViewContext<Self>) {
        match action {
            ContainersAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceContainers);
            }
            ContainersAction::Refresh => {
                self.refresh_now(ctx);
                self.probe_compose_file(ctx);
            }
            ContainersAction::SetScope(scope) => {
                self.scope = *scope;
                self.selected = None;
                self.sync_logs(ctx);
            }
            ContainersAction::Select(id) => {
                self.selected = Some(id.clone());
                self.sync_logs(ctx);
            }
            ContainersAction::OpenDetail(id) => {
                self.selected = Some(id.clone());
                self.detail = Some(DetailState {
                    id: id.clone(),
                    tab: DetailTab::Logs,
                    details: None,
                    stats: None,
                    revealed: HashSet::new(),
                });
                self.detail_scroll = ClippedScrollStateHandle::default();
                self.load_detail(ctx);
                self.sync_logs(ctx);
            }
            ContainersAction::CloseDetail => {
                self.detail = None;
                self.sync_logs(ctx);
            }
            ContainersAction::SetDetailTab(tab) => {
                if let Some(detail) = self.detail.as_mut() {
                    detail.tab = *tab;
                }
                match tab {
                    DetailTab::Resources => self.load_stats(ctx),
                    DetailTab::Environment | DetailTab::Ports | DetailTab::Health => {
                        self.load_detail(ctx)
                    }
                    DetailTab::Logs | DetailTab::Terminal => {}
                }
            }
            ContainersAction::Apply { action, id } => {
                self.apply(*action, vec![id.clone()], ctx);
            }
            ContainersAction::RequestRemove(id) => self.confirm_remove = Some(id.clone()),
            ContainersAction::ConfirmRemove => {
                if let Some(id) = self.confirm_remove.take() {
                    self.apply(ContainerAction::Remove, vec![id], ctx);
                }
            }
            ContainersAction::CancelRemove => self.confirm_remove = None,
            ContainersAction::StartAll => {
                let ids = self.scoped_ids(ctx, |container| !container.state.is_active());
                self.apply(ContainerAction::Start, ids, ctx);
            }
            ContainersAction::StopAll => {
                let ids = self.scoped_ids(ctx, |container| container.state.is_active());
                self.apply(ContainerAction::Stop, ids, ctx);
            }
            ContainersAction::Link(id) => self.link(id, ctx),
            ContainersAction::Unlink(id) => self.unlink(id, ctx),
            ContainersAction::ToggleErrorsOnly => self.errors_only = !self.errors_only,
            ContainersAction::ToggleFollow => {
                self.follow = !self.follow;
                if self.follow {
                    self.log_scroll.scroll_to(Pixels::new(f32::MAX / 4.));
                }
            }
            ContainersAction::SendLogsToChat => {
                if let Some(content) = self.chat_excerpt(ctx) {
                    ctx.dispatch_typed_action_deferred(WorkspaceAction::InsertInInput {
                        content,
                        replace_buffer: false,
                        ensure_agent_mode: false,
                    });
                }
            }
            ContainersAction::CopyLogs => {
                let text = self.visible_log_lines().join("\n");
                ctx.clipboard().write(ClipboardContent::plain_text(text));
                self.notice = Some("Logs copiados.".to_owned());
            }
            ContainersAction::StartDockerDesktop => {
                self.notice = Some(match docker::launch_docker_desktop() {
                    Ok(()) => "Abrindo o Docker Desktop… o painel atualiza sozinho.".to_owned(),
                    Err(error) => error.message(),
                });
                self.docker = DockerStatus::Checking;
            }
            ContainersAction::OpenInstallGuide => ctx.open_url(INSTALL_GUIDE_URL),
            ContainersAction::ComposeUp => self.compose_up(ctx),
            ContainersAction::StopHolderAndStart { holder, id } => {
                let (holder, id) = (holder.clone(), id.clone());
                self.pending.insert(id.clone(), ContainerAction::Start);
                self.pending.insert(holder.clone(), ContainerAction::Stop);
                self.failures.remove(&id);
                let target = id.clone();
                let stopped = holder.clone();
                ctx.spawn(
                    async move {
                        docker::apply(ContainerAction::Stop, vec![holder]).await?;
                        docker::apply(ContainerAction::Start, vec![id]).await
                    },
                    move |me, result, ctx| {
                        me.pending.remove(&target);
                        me.pending.remove(&stopped);
                        if let Err(error) = result {
                            me.record_failure(&target, &error, ctx);
                        }
                        me.refresh_now(ctx);
                    },
                );
            }
            ContainersAction::DismissFailure(id) => {
                self.failures.remove(id);
            }
            ContainersAction::ToggleSecret(key) => {
                if let Some(detail) = self.detail.as_mut()
                    && !detail.revealed.remove(key)
                {
                    detail.revealed.insert(key.clone());
                }
            }
            ContainersAction::Copy(text) => {
                ctx.clipboard()
                    .write(ClipboardContent::plain_text(text.clone()));
                self.notice = Some(format!("Copiado: {text}"));
            }
            ContainersAction::OpenShell(name) => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::RunCommand(format!(
                    "docker exec -it {name} sh"
                )));
            }
            ContainersAction::RefreshStats => self.load_stats(ctx),
            ContainersAction::OpenMenu { id, offset } => self.menu = Some((id.clone(), *offset)),
            ContainersAction::CloseMenu => self.menu = None,
        }
        ctx.notify();
    }

    fn compose_up(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(folder) = self
            .compose
            .as_ref()
            .and_then(|probe| probe.file.as_ref())
            .and_then(|file| file.parent())
            .map(PathBuf::from)
        else {
            return;
        };
        if self.compose_busy {
            return;
        }
        self.compose_busy = true;
        self.notice = Some("Subindo o compose do projeto…".to_owned());
        ctx.spawn(docker::compose_up(folder), |me, result, ctx| {
            me.compose_busy = false;
            me.notice = match result {
                Ok(()) => None,
                Err(error) => Some(format!("O compose não subiu: {}", error.message())),
            };
            me.refresh_now(ctx);
            ctx.notify();
        });
    }
}

impl Entity for ContainersPanel {
    type Event = ();
}

impl View for ContainersPanel {
    fn ui_name() -> &'static str {
        "ContainersPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for ContainersPanel {
    type Action = ContainersAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}
