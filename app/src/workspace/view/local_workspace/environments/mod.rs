//! The project's "Ambientes" side panel: saved sets of services started together.

mod render;
mod run;
mod workbench;
mod workbench_render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use instant::Instant;
use kikito_environments::{
    Environment, Ports, Ready, Service, ServiceKind, compose_stop_arguments, is_trusted,
    load_project, port_free, port_owner, suggest_port, trust, update_project,
};
use local_control::protocol::EnvironmentOperation;
use serde_json::{Value, json};
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

pub(crate) use self::run::ServiceLaunch;
use self::run::{
    ActiveEnvironment, Overall, Phase, Preflight, ServiceRun, ServiceTab, can_start,
    command_progress, overall, phase_after, preflight, probe,
};
use self::workbench::{EnvironmentWorkbench, WorkbenchEvent};
use crate::appearance::Appearance;
use crate::containers::Scope;
use crate::containers::docker;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::{ProjectId, WorkspaceModel, normalize_path_key};
use crate::terminal::view::TerminalView;
use crate::workspace::action::WorkspaceAction;

/// How often the open panel rereads the files, which agents and Git change too.
const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// How often started services are checked.
const TICK: Duration = Duration::from_secs(1);
const PORT_RELEASE: Duration = Duration::from_secs(6);
/// Goes inside double quotes on a shell command line: no quotes, `$`, backticks or line breaks.
const ASK_CLAUDE_PROMPT: &str = "Monte um ambiente de desenvolvimento para este projeto: leia o \
README, os scripts e os arquivos do Docker, descubra os serviços, a ordem e as portas, e salve com \
a ferramenta ambientes_save do MCP kikito. Não inicie nada; eu confiro antes.";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EnvironmentsAction {
    Close,
    SetScope(Scope),
    Select(EnvironmentKey),
    Start(EnvironmentKey),
    TrustAndStart(EnvironmentKey),
    CancelTrust,
    Stop(EnvironmentKey),
    Retry(EnvironmentKey, String),
    InstallAndRetry(EnvironmentKey, String),
    OpenDocker(EnvironmentKey),
    ShowTerminal(EnvironmentKey, String),
    OpenAddress(String),
    EditPort(EnvironmentKey, String),
    CancelPort,
    SuggestPort(u16),
    /// Saves the port in the project's file, instead of only in this window.
    ApplyPort {
        save: bool,
    },
    UsePortNow(EnvironmentKey, String, u16),
    New,
    Edit(EnvironmentKey),
    ResumeWorkbench,
    DiscardWorkbench,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct EnvironmentKey {
    pub project: ProjectId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
struct ListedEnvironment {
    environment: Environment,
    trusted: bool,
    problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct ProjectEnvironments {
    id: ProjectId,
    name: String,
    folder: PathBuf,
    environments: Vec<ListedEnvironment>,
    error: Option<String>,
}

/// The service whose port is being changed.
struct PortEdit {
    key: EnvironmentKey,
    service: String,
    port: Option<u16>,
    check: PortCheck,
}

#[derive(Clone, Debug, PartialEq)]
enum PortCheck {
    Unchanged,
    Invalid,
    Checking,
    Free,
    Busy {
        owner: String,
        suggestion: Option<u16>,
    },
}

pub(crate) struct EnvironmentsPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    loaded: bool,
    projects: Vec<ProjectEnvironments>,
    project: Option<ProjectId>,
    scope: Scope,
    selected: Option<EnvironmentKey>,
    /// Environment waiting for the user to agree with its commands.
    confirming: Option<EnvironmentKey>,
    port_edit: Option<PortEdit>,
    port_input: ViewHandle<EditorView>,
    port_check_task: Option<SpawnedFutureHandle>,
    active: Vec<ActiveEnvironment>,
    runs: Vec<ServiceRun>,
    next_run_id: u64,
    /// Ports chosen for now, kept out of the project's file.
    overrides: HashMap<(ProjectId, String), u16>,
    workbench: Option<ViewHandle<EnvironmentWorkbench>>,
    workbench_shown: bool,
    notice: Option<String>,
    refresh_task: Option<SpawnedFutureHandle>,
    poll_task: Option<SpawnedFutureHandle>,
    ticking: bool,
    last_closed: Option<Instant>,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl EnvironmentsPanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let project = workspace_model.as_ref(ctx).selected_project();
        Self {
            workspace_model,
            visible: false,
            loaded: false,
            projects: Vec::new(),
            project,
            scope: Scope::Project,
            selected: None,
            confirming: None,
            port_edit: None,
            port_input: Self::port_input(ctx),
            port_check_task: None,
            active: Vec::new(),
            runs: Vec::new(),
            next_run_id: 1,
            overrides: HashMap::new(),
            workbench: None,
            workbench_shown: false,
            notice: None,
            refresh_task: None,
            poll_task: None,
            ticking: false,
            last_closed: None,
            width: resizable_state_handle(436.),
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn port_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(12.), appearance),
                    select_all_on_focus: true,
                    ..Default::default()
                },
                ctx,
            )
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => me.check_typed_port(ctx),
            EditorEvent::Enter => me.apply_port(false, ctx),
            EditorEvent::Escape => {
                me.port_edit = None;
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    /// Follows the files on disk only while the panel is shown.
    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            self.notice = None;
            self.refresh(ctx);
        } else {
            for task in [self.poll_task.take(), self.refresh_task.take()]
                .into_iter()
                .flatten()
            {
                task.abort();
            }
        }
        ctx.notify();
    }

    pub(crate) fn set_notice(&mut self, notice: &str, ctx: &mut ViewContext<Self>) {
        self.notice = Some(notice.to_owned());
        ctx.notify();
    }

    fn mouse(&self, kind: &'static str, key: &str) -> MouseStateHandle {
        self.mouse_states
            .borrow_mut()
            .entry((kind, key.to_owned()))
            .or_default()
            .clone()
    }

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let project = self.workspace_model.as_ref(ctx).selected_project();
        if self.project != project {
            self.project = project;
            self.selected = None;
            self.confirming = None;
            self.port_edit = None;
            self.workbench_shown = false;
            ctx.emit(());
            if self.visible {
                self.refresh(ctx);
            }
            ctx.notify();
        }
    }

    // ---- Files --------------------------------------------------------------------------------

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        let folders: Vec<(ProjectId, String, PathBuf)> = self
            .workspace_model
            .as_ref(ctx)
            .projects()
            .map(|project| {
                (
                    project.id,
                    project.name.clone(),
                    PathBuf::from(&project.path),
                )
            })
            .collect();
        for task in [self.poll_task.take(), self.refresh_task.take()]
            .into_iter()
            .flatten()
        {
            task.abort();
        }
        self.refresh_task = Some(ctx.spawn(
            async move {
                folders
                    .into_iter()
                    .map(|(id, name, folder)| read_project(id, name, folder))
                    .collect::<Vec<_>>()
            },
            |me, projects, ctx| {
                me.refresh_task = None;
                if !me.loaded || me.projects != projects {
                    me.loaded = true;
                    me.projects = projects;
                    ctx.notify();
                }
                if me.visible {
                    me.poll_task = Some(ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| {
                        me.poll_task = None;
                        if me.visible {
                            me.refresh(ctx);
                        }
                    }));
                }
            },
        ));
    }

    fn project_folder(&self, id: ProjectId, ctx: &AppContext) -> Option<(String, PathBuf)> {
        self.workspace_model
            .as_ref(ctx)
            .project(id)
            .map(|project| (project.name.clone(), PathBuf::from(&project.path)))
    }

    /// Reads one project now, for actions that must not use a stale list.
    fn reload(&mut self, id: ProjectId, ctx: &AppContext) {
        let Some((name, folder)) = self.project_folder(id, ctx) else {
            return;
        };
        let project = read_project(id, name, folder);
        match self.projects.iter_mut().find(|known| known.id == id) {
            Some(known) => *known = project,
            None => self.projects.push(project),
        }
    }

    fn listed(&self, key: &EnvironmentKey) -> Option<(&ProjectEnvironments, &ListedEnvironment)> {
        let project = self
            .projects
            .iter()
            .find(|project| project.id == key.project)?;
        let listed = project
            .environments
            .iter()
            .find(|listed| listed.environment.name == key.name)?;
        Some((project, listed))
    }

    // ---- Running ------------------------------------------------------------------------------

    fn active(&self, key: &EnvironmentKey) -> Option<&ActiveEnvironment> {
        self.active
            .iter()
            .find(|active| active.project == key.project && active.environment.name == key.name)
    }

    /// The definition that is running, or the saved one.
    fn environment(&self, key: &EnvironmentKey) -> Option<&Environment> {
        self.active(key)
            .map(|active| &active.environment)
            .or_else(|| self.listed(key).map(|(_, listed)| &listed.environment))
    }

    fn overrides_for(&self, project: ProjectId) -> Ports {
        self.overrides
            .iter()
            .filter(|((id, _), _)| *id == project)
            .map(|((_, service), port)| (service.clone(), *port))
            .collect()
    }

    fn ports(&self, project: ProjectId, environment: &Environment) -> Ports {
        environment.ports(&self.overrides_for(project))
    }

    fn run_of(&self, project: ProjectId, service: &Service) -> Option<&ServiceRun> {
        self.runs
            .iter()
            .find(|run| run.project == project && run.service.runs_like(service))
    }

    fn phase_of(&self, key: &EnvironmentKey, service: &Service) -> Option<Phase> {
        self.active(key)?;
        self.run_of(key.project, service)
            .map(|run| run.phase.clone())
    }

    fn overall(&self, key: &EnvironmentKey) -> Overall {
        let Some(active) = self.active(key) else {
            return Overall::Stopped;
        };
        let phases: Vec<Option<Phase>> = active
            .environment
            .services
            .iter()
            .map(|service| self.phase_of(key, service))
            .collect();
        overall(&phases)
    }

    fn start(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) -> Result<(), String> {
        self.reload(key.project, ctx);
        let Some((project, listed)) = self.listed(key) else {
            return Err(format!("O ambiente {} não existe mais.", key.name));
        };
        if let Some(problem) = &listed.problem {
            return Err(format!("Não dá para iniciar: {problem}"));
        }
        let active = ActiveEnvironment {
            project: key.project,
            folder: project.folder.clone(),
            environment: listed.environment.clone(),
        };
        let trusted = listed.trusted;
        self.selected = Some(key.clone());
        if !trusted {
            self.confirming = Some(key.clone());
            if self.project != Some(key.project) {
                self.scope = Scope::All;
            }
            ctx.notify();
            return Ok(());
        }
        self.confirming = None;
        self.notice = None;
        self.active.retain(|other| {
            other.project != key.project || other.environment.name != active.environment.name
        });
        for service in &active.environment.services {
            if let Some(index) = self
                .runs
                .iter()
                .position(|run| run.project == key.project && run.service.runs_like(service))
                && self.runs[index].phase.needs_attention()
            {
                self.close_run(index, ctx);
            }
        }
        self.active.push(active);
        self.advance(ctx);
        self.ensure_ticking(ctx);
        ctx.notify();
        Ok(())
    }

    /// Runs whatever has nothing left to wait for.
    fn advance(&mut self, ctx: &mut ViewContext<Self>) {
        let mut launches = Vec::new();
        for active in &self.active {
            let ports = self.ports(active.project, &active.environment);
            for service in &active.environment.services {
                let run = self.run_of(active.project, service);
                if run.is_some_and(|run| run.phase != Phase::Waiting) {
                    continue;
                }
                let ready = can_start(service, |name| {
                    let other = active.environment.service(name)?;
                    self.run_of(active.project, other)
                        .map(|run| run.phase.clone())
                });
                launches.push((
                    active.project,
                    active.folder.clone(),
                    service.clone(),
                    ports.clone(),
                    ready,
                ));
            }
        }
        for (project, folder, service, ports, ready) in launches {
            let index = match self
                .runs
                .iter()
                .position(|run| run.project == project && run.service.runs_like(&service))
            {
                Some(index) => index,
                None => {
                    let id = self.next_run_id;
                    self.next_run_id += 1;
                    self.runs.push(ServiceRun {
                        id,
                        project,
                        service: service.clone(),
                        phase: Phase::Waiting,
                        ports: ports.clone(),
                        started: Instant::now(),
                        probing: false,
                        install_first: None,
                        tab: None,
                    });
                    self.runs.len() - 1
                }
            };
            // Two environments may share the service: the first one already took it.
            if !ready || self.runs[index].phase != Phase::Waiting {
                continue;
            }
            let known_owners = self.owned_ports(self.runs[index].id);
            // What was just stopped may still hold its port.
            let patience = self
                .last_closed
                .filter(|closed| closed.elapsed() < PORT_RELEASE)
                .map_or(Duration::ZERO, |_| PORT_RELEASE);
            let run = &mut self.runs[index];
            run.phase = Phase::Checking;
            run.ports = ports.clone();
            let id = run.id;
            let working_folder = service.working_folder(&folder);
            ctx.spawn(
                preflight(
                    service,
                    working_folder.clone(),
                    ports,
                    known_owners,
                    patience,
                ),
                move |me, result, ctx| me.after_preflight(id, working_folder, result, ctx),
            );
        }
        ctx.notify();
    }

    /// Ports of the other running services, with who uses each.
    fn owned_ports(&self, except: u64) -> Vec<(u16, String)> {
        self.runs
            .iter()
            .filter(|run| run.id != except && run.tab.is_some())
            .filter_map(|run| {
                let port = *run.ports.get(&run.service.name)?;
                Some((port, self.describe_run(run)))
            })
            .collect()
    }

    fn describe_run(&self, run: &ServiceRun) -> String {
        let environment = self.active.iter().find(|active| {
            active.project == run.project
                && active
                    .environment
                    .services
                    .iter()
                    .any(|service| service.runs_like(&run.service))
        });
        match environment {
            Some(active) => format!("{} ({})", run.service.name, active.environment.name),
            None => run.service.name.clone(),
        }
    }

    fn after_preflight(
        &mut self,
        id: u64,
        folder: PathBuf,
        result: Preflight,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(index) = self.runs.iter().position(|run| run.id == id) else {
            return;
        };
        match result {
            Preflight::Stop(phase) => {
                self.runs[index].phase = phase;
                self.advance(ctx);
            }
            Preflight::Go => {
                let environment = self
                    .active
                    .iter()
                    .find(|active| {
                        active.project == self.runs[index].project
                            && active
                                .environment
                                .services
                                .iter()
                                .any(|service| service.runs_like(&self.runs[index].service))
                    })
                    .map(|active| active.environment.name.clone())
                    .unwrap_or_default();
                let run = &mut self.runs[index];
                run.phase = Phase::Starting;
                run.started = Instant::now();
                let commands = run
                    .install_first
                    .take()
                    .into_iter()
                    .chain([run.typed_command()])
                    .collect();
                ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalEnvironmentService(
                    ServiceLaunch {
                        run_id: id,
                        project: run.project,
                        environment,
                        service: run.service.name.clone(),
                        folder,
                        commands,
                        variables: run.service.environment_variables(&run.ports),
                    },
                ));
            }
        }
        ctx.notify();
    }

    /// Whether the run that asked for a terminal was not stopped meanwhile.
    pub(crate) fn wants(&self, run_id: u64) -> bool {
        self.runs.iter().any(|run| run.id == run_id)
    }

    /// The input of this panel or its editor that has the keyboard.
    pub(crate) fn focused_input(&self, app: &AppContext) -> Option<ViewHandle<EditorView>> {
        if self.port_input.is_focused(app) {
            return Some(self.port_input.clone());
        }
        self.workbench.as_ref()?.as_ref(app).focused_field(app)
    }

    /// Tells the panel which terminal runs a service.
    pub(crate) fn attach_terminal(
        &mut self,
        run_id: u64,
        workspace_tab_id: String,
        terminal: &ViewHandle<TerminalView>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(run) = self.runs.iter_mut().find(|run| run.id == run_id) else {
            return;
        };
        run.tab = Some(ServiceTab {
            workspace_tab_id,
            terminal: terminal.downgrade(),
        });
        ctx.notify();
    }

    pub(crate) fn on_tab_closed(&mut self, workspace_tab_id: &str, ctx: &mut ViewContext<Self>) {
        let Some(run) = self.runs.iter_mut().find(|run| {
            run.tab
                .as_ref()
                .is_some_and(|tab| tab.workspace_tab_id == workspace_tab_id)
        }) else {
            return;
        };
        run.tab = None;
        match run.service.kind {
            // The container goes on without the terminal that started it.
            ServiceKind::Container if run.phase == Phase::Ready => {}
            ServiceKind::Container | ServiceKind::Command | ServiceKind::Preparation => {
                run.phase = Phase::Failed {
                    message: "O terminal foi fechado.".to_owned(),
                    install: None,
                };
            }
        }
        ctx.notify();
    }

    fn ensure_ticking(&mut self, ctx: &mut ViewContext<Self>) {
        if self.ticking || self.active.is_empty() {
            return;
        }
        self.ticking = true;
        ctx.spawn(Timer::after(TICK), |me, _, ctx| {
            me.ticking = false;
            me.tick(ctx);
            me.ensure_ticking(ctx);
        });
    }

    fn tick(&mut self, ctx: &mut ViewContext<Self>) {
        let mut changed = false;
        for index in 0..self.runs.len() {
            let run = &self.runs[index];
            let failed_while_running = matches!(run.phase, Phase::Failed { .. });
            if !matches!(run.phase, Phase::Starting | Phase::Ready) && !failed_while_running {
                continue;
            }
            // Containers don't depend on the terminal once they are up.
            if run.phase == Phase::Ready && run.service.kind != ServiceKind::Command {
                continue;
            }
            let Some(terminal) = run.tab.as_ref().and_then(|tab| tab.terminal.upgrade(ctx)) else {
                continue;
            };
            let progress = command_progress(terminal.as_ref(ctx), &run.typed_command());
            if failed_while_running && matches!(progress, run::CommandProgress::Finished { .. }) {
                continue;
            }
            let is_running = progress == run::CommandProgress::Running;
            let folder = self
                .active
                .iter()
                .find(|active| active.project == run.project)
                .map(|active| run.service.working_folder(&active.folder))
                .unwrap_or_default();
            match phase_after(&run.service, progress, &folder) {
                Some(phase) if phase != run.phase => {
                    self.runs[index].phase = phase;
                    changed = true;
                    continue;
                }
                Some(_) => continue,
                None => {}
            }
            if run.phase == Phase::Ready || (failed_while_running && !is_running) {
                continue;
            }
            let timeout = Duration::from_secs(run.service.timeout_seconds);
            if run.phase == Phase::Starting && run.started.elapsed() > timeout {
                self.runs[index].phase = Phase::Failed {
                    message: format!(
                        "Não ficou pronto em {} s ({}).",
                        self.runs[index].service.timeout_seconds,
                        self.runs[index].service.ready.describe()
                    ),
                    install: None,
                };
                changed = true;
                continue;
            }
            if !run.probing {
                self.probe(index, ctx);
            }
        }
        if changed {
            self.advance(ctx);
            ctx.notify();
        }
    }

    fn probe(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let run = &mut self.runs[index];
        if matches!(run.service.ready, Ready::Finished | Ready::Opened) {
            return;
        }
        run.probing = true;
        let id = run.id;
        ctx.spawn(
            probe(run.service.clone(), run.ports.clone()),
            move |me, ready, ctx| {
                let Some(run) = me.runs.iter_mut().find(|run| run.id == id) else {
                    return;
                };
                run.probing = false;
                if ready
                    && run.tab.is_some()
                    && matches!(run.phase, Phase::Starting | Phase::Failed { .. })
                {
                    run.phase = Phase::Ready;
                    me.advance(ctx);
                    ctx.notify();
                }
            },
        );
    }

    fn stop(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) {
        let Some(position) = self.active.iter().position(|active| {
            active.project == key.project && active.environment.name == key.name
        }) else {
            return;
        };
        let stopped = self.active.remove(position);
        let still_used = |run: &ServiceRun| {
            self.active.iter().any(|active| {
                active.project == run.project
                    && active
                        .environment
                        .services
                        .iter()
                        .any(|service| service.runs_like(&run.service))
            })
        };
        let kept: Vec<String> = self
            .runs
            .iter()
            .filter(|run| still_used(run))
            .filter(|run| {
                run.project == key.project
                    && stopped
                        .environment
                        .services
                        .iter()
                        .any(|service| service.runs_like(&run.service))
            })
            .map(|run| run.service.name.clone())
            .collect();
        let unused: Vec<u64> = self
            .runs
            .iter()
            .filter(|run| !still_used(run))
            .map(|run| run.id)
            .collect();
        self.notice = (!kept.is_empty()).then(|| {
            format!(
                "Continua rodando, porque outro ambiente usa: {}.",
                kept.join(", ")
            )
        });
        for id in unused {
            if let Some(index) = self.runs.iter().position(|run| run.id == id) {
                self.stop_container(index, &stopped.folder, ctx);
                self.close_run(index, ctx);
            }
        }
        ctx.notify();
    }

    fn stop_container(&mut self, index: usize, project: &Path, ctx: &mut ViewContext<Self>) {
        let run = &self.runs[index];
        if run.service.kind != ServiceKind::Container
            || !matches!(
                run.phase,
                Phase::Starting | Phase::Ready | Phase::Failed { .. }
            )
        {
            return;
        }
        let name = run.service.name.clone();
        let Some(arguments) = compose_stop_arguments(&run.command_line()) else {
            self.notice = Some(format!(
                "{name} continua rodando: pare no painel Containers."
            ));
            return;
        };
        let folder = run.service.working_folder(project);
        let variables = run.service.environment_variables(&run.ports);
        ctx.spawn(
            async move { docker::run_with_variables(arguments, folder, variables).await },
            move |me, result, ctx| {
                if let Err(error) = result {
                    me.notice = Some(format!("{name} não parou: {}", error.message()));
                    ctx.notify();
                }
            },
        );
    }

    /// Forgets a run and closes its terminal, which ends what runs in it.
    fn close_run(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let run = self.runs.remove(index);
        if let Some(tab) = run.tab {
            self.last_closed = Some(Instant::now());
            ctx.dispatch_typed_action_deferred(WorkspaceAction::CloseLocalEnvironmentService(
                tab.workspace_tab_id,
            ));
        }
    }

    /// Runs one service again, after what it waits for.
    fn restart(
        &mut self,
        project: ProjectId,
        service: &str,
        install_first: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        while let Some(index) = self
            .runs
            .iter()
            .position(|run| run.project == project && run.service.name == service)
        {
            self.close_run(index, ctx);
        }
        self.advance(ctx);
        if let Some(run) = self
            .runs
            .iter_mut()
            .find(|run| run.project == project && run.service.name == service)
        {
            run.install_first = install_first;
        }
        self.ensure_ticking(ctx);
        ctx.notify();
    }

    // ---- Ports --------------------------------------------------------------------------------

    fn edit_port(&mut self, key: &EnvironmentKey, service: &str, ctx: &mut ViewContext<Self>) {
        let port = self
            .environment(key)
            .map(|environment| self.ports(key.project, environment))
            .and_then(|ports| ports.get(service).copied());
        self.port_edit = Some(PortEdit {
            key: key.clone(),
            service: service.to_owned(),
            port,
            check: PortCheck::Unchanged,
        });
        let text = port.map(|port| port.to_string()).unwrap_or_default();
        self.port_input.update(ctx, |editor, ctx| {
            editor.set_buffer_text_ignoring_undo(&text, ctx)
        });
        ctx.focus(&self.port_input);
        ctx.notify();
    }

    fn check_typed_port(&mut self, ctx: &mut ViewContext<Self>) {
        let text = self.port_input.as_ref(ctx).buffer_text(ctx);
        let typed = text.trim().parse::<u16>().ok().filter(|port| *port > 0);
        let Some(edit) = &self.port_edit else {
            return;
        };
        let current = self
            .environment(&edit.key)
            .map(|environment| self.ports(edit.key.project, environment))
            .unwrap_or_default();
        let unchanged = typed.is_some() && typed == current.get(&edit.service).copied();
        let sibling = current
            .iter()
            .find(|(name, port)| **name != edit.service && Some(**port) == typed)
            .map(|(name, _)| name.clone());
        let known = typed.and_then(|typed| {
            self.owned_ports(0)
                .into_iter()
                .find(|(port, _)| *port == typed)
                .map(|(_, owner)| owner)
        });
        if let Some(task) = self.port_check_task.take() {
            task.abort();
        }
        let Some(edit) = &mut self.port_edit else {
            return;
        };
        edit.port = typed;
        edit.check = match typed {
            None => PortCheck::Invalid,
            Some(_) if unchanged => PortCheck::Unchanged,
            Some(_) => PortCheck::Checking,
        };
        if let (Some(port), PortCheck::Checking) = (typed, &edit.check) {
            let taken: HashSet<u16> = current.values().copied().collect();
            self.port_check_task = Some(ctx.spawn(
                async move {
                    let owner = match sibling.or(known) {
                        Some(owner) => Some(owner),
                        None if port_free(port) => None,
                        None => Some(
                            port_owner(port)
                                .map_or_else(|| "outro programa".to_owned(), |owner| owner.program),
                        ),
                    };
                    match owner {
                        None => PortCheck::Free,
                        Some(owner) => PortCheck::Busy {
                            owner,
                            suggestion: suggest_port(port, &taken),
                        },
                    }
                },
                move |me, check, ctx| {
                    if let Some(edit) = &mut me.port_edit
                        && edit.port == Some(port)
                    {
                        edit.check = check;
                        ctx.notify();
                    }
                },
            ));
        }
        ctx.notify();
    }

    fn apply_port(&mut self, save: bool, ctx: &mut ViewContext<Self>) {
        let Some(edit) = self
            .port_edit
            .take_if(|edit| edit.check == PortCheck::Free && edit.port.is_some())
        else {
            return;
        };
        if let Some(port) = edit.port {
            self.use_port(&edit.key, &edit.service, port, save, ctx);
        }
    }

    fn use_port(
        &mut self,
        key: &EnvironmentKey,
        service: &str,
        port: u16,
        save: bool,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(environment) = self.environment(key).cloned() else {
            return;
        };
        let override_key = (key.project, service.to_owned());
        if save {
            let Some((_, folder)) = self.project_folder(key.project, ctx) else {
                return;
            };
            if let Err(error) = save_port(&folder, &environment, service, port) {
                self.notice = Some(format!("Não salvou: {error:#}"));
                ctx.notify();
                return;
            }
            self.overrides.remove(&override_key);
            for active in &mut self.active {
                if active.project == key.project {
                    set_port(&mut active.environment, &environment, service, port);
                }
            }
            self.reload(key.project, ctx);
        } else {
            self.overrides.insert(override_key, port);
        }
        let affected: Vec<String> = std::iter::once(service.to_owned())
            .chain(
                environment
                    .port_dependents(service)
                    .into_iter()
                    .map(|(name, _)| name.to_owned()),
            )
            .collect();
        if self.active(key).is_some() {
            for name in affected {
                self.restart(key.project, &name, None, ctx);
            }
        }
        ctx.notify();
    }

    // ---- Workbench ----------------------------------------------------------------------------

    /// The "Novo" and "Editar" screen, which takes the place of the project's content.
    pub(crate) fn shown_workbench(&self) -> Option<&ViewHandle<EnvironmentWorkbench>> {
        self.workbench
            .as_ref()
            .filter(|_| self.visible && self.workbench_shown)
    }

    pub(crate) fn hide_workbench(&mut self, ctx: &mut ViewContext<Self>) {
        if self.workbench_shown {
            self.workbench_shown = false;
            ctx.emit(());
            ctx.notify();
        }
    }

    fn open_workbench(
        &mut self,
        project: ProjectId,
        environment: Option<Environment>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some((name, folder)) = self.project_folder(project, ctx) else {
            return;
        };
        let workbench = ctx.add_typed_action_view(|ctx| {
            EnvironmentWorkbench::new(project, name, folder, environment, ctx)
        });
        ctx.subscribe_to_view(&workbench, |me, _, event, ctx| match event {
            WorkbenchEvent::Closed => {
                me.workbench = None;
                me.workbench_shown = false;
                ctx.emit(());
                ctx.notify();
            }
            WorkbenchEvent::Saved(key) => {
                me.workbench = None;
                me.workbench_shown = false;
                ctx.emit(());
                me.selected = Some(key.clone());
                me.notice = me
                    .active(key)
                    .is_some()
                    .then(|| "Salvo. Pare e inicie de novo para usar as mudanças.".to_owned());
                me.refresh(ctx);
                ctx.notify();
            }
            WorkbenchEvent::AskClaude => {
                me.workbench = None;
                me.workbench_shown = false;
                ctx.emit(());
                ctx.dispatch_typed_action_deferred(WorkspaceAction::SendToLocalProjectAgent {
                    text: ASK_CLAUDE_PROMPT.to_owned(),
                    launch: true,
                });
                ctx.notify();
            }
        });
        self.workbench = Some(workbench);
        self.workbench_shown = true;
        ctx.emit(());
        ctx.notify();
    }

    // ---- Control by agents --------------------------------------------------------------------

    /// Project whose folder is `folder` or the closest one around it.
    fn project_at(&self, folder: &str, ctx: &AppContext) -> Option<ProjectId> {
        let key = normalize_path_key(folder).ok()?;
        self.workspace_model
            .as_ref(ctx)
            .projects()
            .filter_map(|project| Some((project.id, normalize_path_key(&project.path).ok()?)))
            .filter(|(_, project)| {
                key.strip_prefix(project.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
            })
            .max_by_key(|(_, project)| project.len())
            .map(|(id, _)| id)
    }

    pub(crate) fn control(
        &mut self,
        operation: EnvironmentOperation,
        folder: &str,
        name: Option<&str>,
        ctx: &mut ViewContext<Self>,
    ) -> Result<Value, String> {
        let project = self
            .project_at(folder, ctx)
            .ok_or_else(|| format!("nenhum projeto do Kikito contém a pasta {folder}"))?;
        self.reload(project, ctx);
        let key = |name: Option<&str>| {
            name.map(|name| EnvironmentKey {
                project,
                name: name.to_owned(),
            })
            .ok_or_else(|| "informe o nome do ambiente".to_owned())
        };
        match operation {
            EnvironmentOperation::Status => {}
            EnvironmentOperation::Start => self.start(&key(name)?, ctx)?,
            EnvironmentOperation::Stop => self.stop(&key(name)?, ctx),
        }
        let environments: Vec<Value> = self
            .projects
            .iter()
            .filter(|known| known.id == project)
            .flat_map(|known| &known.environments)
            .filter(|listed| name.is_none_or(|name| listed.environment.name == name))
            .map(|listed| self.describe(project, listed))
            .collect();
        Ok(json!({ "environments": environments }))
    }

    pub(crate) fn is_confirming(&self) -> bool {
        self.confirming.is_some()
    }

    fn describe(&self, project: ProjectId, listed: &ListedEnvironment) -> Value {
        let key = EnvironmentKey {
            project,
            name: listed.environment.name.clone(),
        };
        let environment = self.environment(&key).unwrap_or(&listed.environment);
        let ports = self.ports(project, environment);
        let state = match self.overall(&key) {
            Overall::Stopped if self.confirming.as_ref() == Some(&key) => {
                "esperando o usuário conferir os comandos no painel Ambientes"
            }
            Overall::Stopped => "parado",
            Overall::Starting { .. } => "iniciando",
            Overall::Running { .. } => "rodando",
            Overall::Attention => "precisa de atenção",
        };
        let services: Vec<Value> = environment
            .services
            .iter()
            .map(|service| {
                json!({
                    "name": service.name,
                    "port": ports.get(&service.name),
                    "url": service.address(&ports),
                    "state": self
                        .phase_of(&key, service)
                        .map_or_else(|| "parado".to_owned(), |phase| render::phase_label(service, &phase)),
                })
            })
            .collect();
        json!({
            "name": environment.name,
            "state": state,
            "trusted": listed.trusted,
            "problem": listed.problem,
            "services": services,
        })
    }

    fn handle(&mut self, action: &EnvironmentsAction, ctx: &mut ViewContext<Self>) {
        match action {
            EnvironmentsAction::Close => ctx
                .dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceEnvironments),
            EnvironmentsAction::SetScope(scope) => {
                self.scope = *scope;
                self.scroll = ClippedScrollStateHandle::default();
            }
            EnvironmentsAction::Select(key) => {
                self.selected = if self.selected.as_ref() == Some(key) {
                    None
                } else {
                    Some(key.clone())
                };
                self.port_edit = None;
                self.confirming = None;
            }
            EnvironmentsAction::Start(key) => {
                if let Err(problem) = self.start(key, ctx) {
                    self.notice = Some(problem);
                }
            }
            EnvironmentsAction::TrustAndStart(key) => {
                // What the user read on screen is what gets trusted; `start` reads the file again.
                let result = self
                    .listed(key)
                    .map(|(project, listed)| trust(&project.folder, &listed.environment));
                match result {
                    Some(Ok(())) => {
                        if let Err(problem) = self.start(key, ctx) {
                            self.notice = Some(problem);
                        }
                    }
                    Some(Err(error)) => self.notice = Some(format!("Não salvou: {error:#}")),
                    None => {}
                }
            }
            EnvironmentsAction::CancelTrust => self.confirming = None,
            EnvironmentsAction::Stop(key) => self.stop(key, ctx),
            EnvironmentsAction::Retry(key, service) => {
                self.restart(key.project, service, None, ctx)
            }
            EnvironmentsAction::InstallAndRetry(key, service) => {
                let install = self
                    .runs
                    .iter()
                    .find(|run| run.project == key.project && run.service.name == *service)
                    .and_then(|run| match &run.phase {
                        Phase::Failed { install, .. } => install.clone(),
                        Phase::Waiting
                        | Phase::Checking
                        | Phase::Starting
                        | Phase::Ready
                        | Phase::External
                        | Phase::Busy { .. }
                        | Phase::DockerClosed => None,
                    });
                self.restart(key.project, service, install, ctx);
            }
            EnvironmentsAction::OpenDocker(key) => self.open_docker(key.clone(), ctx),
            EnvironmentsAction::ShowTerminal(key, service) => {
                let tab = self
                    .runs
                    .iter()
                    .find(|run| run.project == key.project && run.service.name == *service)
                    .and_then(|run| run.tab.as_ref());
                if let Some(tab) = tab {
                    ctx.dispatch_typed_action_deferred(
                        WorkspaceAction::ShowLocalEnvironmentService(tab.workspace_tab_id.clone()),
                    );
                }
            }
            EnvironmentsAction::OpenAddress(address) => {
                if cfg!(all(
                    windows,
                    feature = "local_fs",
                    feature = "project-browser"
                )) {
                    ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalBrowserAt {
                        address: Some(address.clone()),
                        terminal_session: None,
                    });
                } else {
                    ctx.open_url(address);
                }
            }
            EnvironmentsAction::EditPort(key, service) => self.edit_port(key, service, ctx),
            EnvironmentsAction::CancelPort => self.port_edit = None,
            EnvironmentsAction::SuggestPort(port) => {
                let text = port.to_string();
                self.port_input.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo(&text, ctx)
                });
                self.check_typed_port(ctx);
            }
            EnvironmentsAction::ApplyPort { save } => self.apply_port(*save, ctx),
            EnvironmentsAction::UsePortNow(key, service, port) => {
                self.use_port(key, service, *port, false, ctx)
            }
            EnvironmentsAction::New => {
                if let Some(project) = self.project {
                    self.open_workbench(project, None, ctx);
                }
            }
            EnvironmentsAction::Edit(key) => {
                self.reload(key.project, ctx);
                let environment = self
                    .listed(key)
                    .map(|(_, listed)| listed.environment.clone());
                if environment.is_some() {
                    self.open_workbench(key.project, environment, ctx);
                }
            }
            EnvironmentsAction::ResumeWorkbench => {
                self.workbench_shown = true;
                ctx.emit(());
            }
            EnvironmentsAction::DiscardWorkbench => {
                self.workbench = None;
                self.workbench_shown = false;
                ctx.emit(());
            }
        }
        ctx.notify();
    }

    /// Opens Docker and goes on when it answers, for up to two minutes.
    fn open_docker(&mut self, key: EnvironmentKey, ctx: &mut ViewContext<Self>) {
        if let Err(error) = docker::launch_docker_desktop() {
            self.notice = Some(format!("Não abriu o Docker: {}", error.message()));
            return;
        }
        self.notice = Some("Abrindo o Docker… continuo quando ele responder.".to_owned());
        ctx.spawn(
            async {
                for _ in 0..40 {
                    if docker::probe().await == docker::DockerStatus::Running {
                        return true;
                    }
                    Timer::after(Duration::from_secs(3)).await;
                }
                false
            },
            move |me, running, ctx| {
                if !running {
                    me.notice = Some("O Docker não respondeu. Veja se ele abriu.".to_owned());
                    ctx.notify();
                    return;
                }
                me.notice = None;
                let waiting: Vec<String> = me
                    .runs
                    .iter()
                    .filter(|run| run.project == key.project && run.phase == Phase::DockerClosed)
                    .map(|run| run.service.name.clone())
                    .collect();
                for service in waiting {
                    me.restart(key.project, &service, None, ctx);
                }
                ctx.notify();
            },
        );
    }
}

fn read_project(id: ProjectId, name: String, folder: PathBuf) -> ProjectEnvironments {
    let (environments, error) = match load_project(&folder) {
        Ok(project) => (project.environments, None),
        Err(error) => (Vec::new(), Some(format!("{error:#}"))),
    };
    let environments = environments
        .into_iter()
        .map(|environment| ListedEnvironment {
            trusted: is_trusted(&folder, &environment),
            problem: environment
                .validate()
                .err()
                .map(|error| format!("{error:#}")),
            environment,
        })
        .collect();
    ProjectEnvironments {
        id,
        name,
        folder,
        environments,
        error,
    }
}

/// Changes the port wherever the same service appears, so environments that share it agree.
fn set_port(environment: &mut Environment, edited: &Environment, service: &str, port: u16) -> bool {
    let Some(original) = edited.service(service) else {
        return false;
    };
    let mut changed = false;
    for candidate in &mut environment.services {
        if candidate.runs_like(original) {
            candidate.port = Some(port);
            changed = true;
        }
    }
    changed
}

fn save_port(folder: &Path, edited: &Environment, service: &str, port: u16) -> anyhow::Result<()> {
    update_project(folder, |project| {
        let mut changed = false;
        for environment in &mut project.environments {
            changed |= set_port(environment, edited, service, port);
        }
        anyhow::ensure!(changed, "o serviço {service} mudou no arquivo");
        Ok(())
    })
}

impl Entity for EnvironmentsPanel {
    /// The editor appeared or went away.
    type Event = ();
}

impl View for EnvironmentsPanel {
    fn ui_name() -> &'static str {
        "EnvironmentsPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for EnvironmentsPanel {
    type Action = EnvironmentsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}
