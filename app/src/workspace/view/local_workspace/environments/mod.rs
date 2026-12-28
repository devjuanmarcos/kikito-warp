//! The project's "Ambientes" side panel: saved sets of services started together.

mod confirmations;
mod logs;
mod logs_render;
mod menu;
mod place;
mod render;
mod run;
mod screen;
mod screen_render;
mod workbench;
mod workbench_render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Local;
use futures::StreamExt as _;
use instant::Instant;
use kikito_environments::{
    Environment, Ports, Ready, Service, ServiceKind, compose_stop_arguments, end_program,
    is_trusted, load_project, port_free, port_owner, service_mark, suggest_port, trust,
    update_project,
};
use local_control::protocol::{EnvironmentOperation, EnvironmentRunParams};
use pathfinder_color::ColorU;
use pathfinder_geometry::vector::Vector2F;
use serde_json::{Value, json};
use warpui::r#async::{SpawnedFutureHandle, SpawnedLocalStream, Timer};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use self::confirmations::{Confirmations, stopped_note};
use self::logs::{EnvironmentLogs, KEPT_LINES, LogsEvent, ServiceLog, joined_text};
pub(crate) use self::place::Place;
use self::place::{InnerFolders, linked_worktree};
pub(super) use self::render::{GRAY_DOT, RED_DOT};
pub(crate) use self::run::ServiceLaunch;
use self::run::{
    ActiveEnvironment, Overall, Phase, Preflight, Restarts, ServiceRun, Step, can_start,
    containers_of, new_lines, next_step, overall, phase_from_containers, preflight, probe,
};
pub(super) use self::run::{CommandProgress, command_progress, commands_in, last_run};
use self::screen::{Screen, Showing};
pub(super) use self::screen::{close as close_terminal, interrupt as interrupt_terminal};
use self::workbench::{EnvironmentWorkbench, WorkbenchEvent};
use super::project_folders::{folder_label, owner, project_folders};
use crate::appearance::Appearance;
use crate::containers::docker::{self, ContainerAction};
use crate::containers::{ContainerSummary, Scope};
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::{ProjectId, WorkspaceModel};
use crate::workspace::action::WorkspaceAction;

/// How often the open panel rereads the files, which agents and Git change too.
const POLL_INTERVAL: Duration = Duration::from_secs(3);
/// How often started services are checked.
const TICK: Duration = Duration::from_secs(1);
/// How often the containers that services start by name are checked.
const CONTAINERS_INTERVAL: Duration = Duration::from_secs(3);
/// Lines of history a container's log brings when the logs screen opens.
const CONTAINER_TAIL: usize = 300;
const PORT_RELEASE: Duration = Duration::from_secs(6);
/// Goes inside double quotes on a shell command line: no quotes, `$`, backticks or line breaks.
const ASK_CLAUDE_PROMPT: &str = "Monte um ambiente de desenvolvimento para este projeto: leia o \
README, os scripts e os arquivos do Docker, descubra os serviços, a ordem e as portas, e salve com \
a ferramenta ambientes_save do MCP kikito. Não inicie nada; eu confiro antes.";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EnvironmentsAction {
    Close,
    SetScope(Scope),
    /// Shows the services and the terminals of an environment.
    Open(EnvironmentKey),
    /// Goes back from an environment to the list.
    Back,
    Start(EnvironmentKey),
    TrustAndStart(EnvironmentKey),
    CancelTrust(EnvironmentKey),
    Stop(EnvironmentKey),
    StopService(EnvironmentKey, String),
    Retry(EnvironmentKey, String),
    InstallAndRetry(EnvironmentKey, String),
    OpenDocker(EnvironmentKey),
    ShowTerminal(EnvironmentKey, String),
    ShowLogs(EnvironmentKey),
    OpenAddress(String),
    EditPort(EnvironmentKey, String),
    CancelPort,
    SuggestPort(u16),
    /// Saves the port in the project's file, instead of only in this window.
    ApplyPort {
        save: bool,
    },
    UsePortNow(EnvironmentKey, String, u16),
    /// Ends what already runs the service and opens it in a terminal of the environment.
    TakeOver(EnvironmentKey, String),
    New,
    Edit(EnvironmentKey),
    ResumeWorkbench,
    DiscardWorkbench,
    /// Opens a row's menu at this offset from the row's top-left corner.
    OpenMenu {
        target: MenuTarget,
        offset: Vector2F,
    },
    CloseMenu,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum MenuTarget {
    Environment(EnvironmentKey),
    Service(EnvironmentKey, String),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct EnvironmentKey {
    pub place: Place,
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
    place: Place,
    name: String,
    folder: PathBuf,
    environments: Vec<ListedEnvironment>,
    error: Option<String>,
}

/// Port chosen for now, kept out of the project's file.
struct PortOverride {
    place: Place,
    service: Service,
    port: u16,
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

/// A container whose log is being read for the logs screen.
struct FollowedContainer {
    id: String,
    task: Option<SpawnedFutureHandle>,
    /// Reading stops when it is dropped.
    _stream: SpawnedLocalStream,
}

pub(crate) struct EnvironmentsPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    loaded: bool,
    projects: Vec<ProjectEnvironments>,
    inner_folders: InnerFolders,
    project: Option<ProjectId>,
    scope: Scope,
    confirmations: Confirmations,
    port_edit: Option<PortEdit>,
    /// Row whose menu is open, and the menu's offset from it.
    menu: Option<(MenuTarget, Vector2F)>,
    port_input: ViewHandle<EditorView>,
    port_check_task: Option<SpawnedFutureHandle>,
    active: Vec<ActiveEnvironment>,
    runs: Vec<ServiceRun>,
    next_run_id: u64,
    overrides: Vec<PortOverride>,
    workbench: Option<ViewHandle<EnvironmentWorkbench>>,
    screen: Option<Screen>,
    logs: Vec<ServiceLog>,
    logs_view: Option<ViewHandle<EnvironmentLogs>>,
    followed: Vec<FollowedContainer>,
    /// Tells answers about an earlier logs screen from the current one.
    follow_generation: u64,
    /// Color that sums up the started environments of each project.
    signals: HashMap<ProjectId, ColorU>,
    notice: Option<String>,
    refresh_task: Option<SpawnedFutureHandle>,
    poll_task: Option<SpawnedFutureHandle>,
    ticking: bool,
    watching_containers: bool,
    /// Names of the containers running now, once Docker told.
    running_containers: Option<HashSet<String>>,
    /// Containers being stopped, which a service must not start meanwhile.
    stopping_containers: HashSet<String>,
    last_closed: Option<Instant>,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    services_scroll: ClippedScrollStateHandle,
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
            inner_folders: InnerFolders::default(),
            project,
            scope: Scope::Project,
            confirmations: Confirmations::default(),
            port_edit: None,
            menu: None,
            port_input: Self::port_input(ctx),
            port_check_task: None,
            active: Vec::new(),
            runs: Vec::new(),
            next_run_id: 1,
            overrides: Vec::new(),
            workbench: None,
            screen: None,
            signals: HashMap::new(),
            logs: Vec::new(),
            logs_view: None,
            followed: Vec::new(),
            follow_generation: 0,
            notice: None,
            refresh_task: None,
            poll_task: None,
            ticking: false,
            watching_containers: false,
            running_containers: None,
            stopping_containers: HashSet::new(),
            last_closed: None,
            width: resizable_state_handle(436.),
            scroll: ClippedScrollStateHandle::default(),
            services_scroll: ClippedScrollStateHandle::default(),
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
        self.menu = None;
        if visible {
            self.notice = None;
            self.refresh(ctx);
        } else {
            match self.screen {
                Some(Screen::Environment { .. }) => self.set_screen(None, ctx),
                Some(Screen::Workbench { .. }) => ctx.emit(EnvironmentsEvent::ScreenClosed),
                None => {}
            }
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
            self.port_edit = None;
            self.set_screen(None, ctx);
            if self.visible {
                self.refresh(ctx);
            }
            ctx.notify();
        }
    }

    // ---- Files --------------------------------------------------------------------------------

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        let app: &AppContext = ctx;
        let folders: Vec<(Place, String, PathBuf)> = self
            .workspace_model
            .as_ref(app)
            .projects()
            .flat_map(|project| {
                std::iter::once(Place::from(project.id))
                    .chain(self.inner_folders.places_in(project.id))
            })
            .filter_map(|place| {
                let (name, folder) = self.folder_of(place, app)?;
                Some((place, name, folder))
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
                    .map(|(place, name, folder)| read_project(place, name, folder))
                    .collect::<Vec<_>>()
            },
            |me, projects, ctx| {
                me.refresh_task = None;
                if !me.loaded || me.projects != projects {
                    me.loaded = true;
                    me.projects = projects;
                    ctx.notify();
                }
                me.ensure_watching_containers(ctx);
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

    /// Name and folder of `place`.
    fn folder_of(&self, place: Place, ctx: &AppContext) -> Option<(String, PathBuf)> {
        let project = self.workspace_model.as_ref(ctx).project(place.project)?;
        Some(match self.inner_folders.folder(place) {
            Some(folder) => (
                format!("{} / {}", project.name, folder_label(folder)),
                folder.to_path_buf(),
            ),
            None => (project.name.clone(), PathBuf::from(&project.path)),
        })
    }

    /// Reads one place now, for actions that must not use a stale list.
    fn reload(&mut self, place: Place, ctx: &AppContext) {
        let Some((name, folder)) = self.folder_of(place, ctx) else {
            return;
        };
        let project = read_project(place, name, folder);
        match self.projects.iter_mut().find(|known| known.place == place) {
            Some(known) => *known = project,
            None => self.projects.push(project),
        }
    }

    fn listed(&self, key: &EnvironmentKey) -> Option<(&ProjectEnvironments, &ListedEnvironment)> {
        let project = self
            .projects
            .iter()
            .find(|project| project.place == key.place)?;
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
            .find(|active| active.place == key.place && active.environment.name == key.name)
    }

    /// The definition that is running, or the saved one.
    fn environment(&self, key: &EnvironmentKey) -> Option<&Environment> {
        self.active(key)
            .map(|active| &active.environment)
            .or_else(|| self.listed(key).map(|(_, listed)| &listed.environment))
    }

    fn service(&self, key: &EnvironmentKey, name: &str) -> Option<Service> {
        self.environment(key)?.service(name).cloned()
    }

    fn override_of(&self, place: Place, service: &Service) -> Option<u16> {
        self.overrides
            .iter()
            .find(|known| known.place == place && known.service.runs_like(service))
            .map(|known| known.port)
    }

    fn ports(&self, place: Place, environment: &Environment) -> Ports {
        let overrides = environment
            .services
            .iter()
            .filter_map(|service| Some((service.name.clone(), self.override_of(place, service)?)))
            .collect();
        environment.ports(&overrides)
    }

    /// The commands of `key` the user is looking at before agreeing to run them.
    fn confirming(&self, key: &EnvironmentKey) -> Option<&Environment> {
        self.confirmations.shown(key)
    }

    fn run_of(&self, place: Place, service: &Service) -> Option<&ServiceRun> {
        self.runs
            .iter()
            .find(|run| run.place == place && run.service.runs_like(service))
    }

    fn phase_of(&self, key: &EnvironmentKey, service: &Service) -> Option<Phase> {
        self.active(key)?;
        self.run_of(key.place, service).map(|run| run.phase.clone())
    }

    /// How many times the service fell after being ready, since the environment started.
    fn falls(&self, key: &EnvironmentKey, service: &Service) -> u32 {
        self.active(key)
            .and_then(|_| self.run_of(key.place, service))
            .map_or(0, |run| run.restarts.falls)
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

    /// Starts what an agent asked for without the check of the commands: an agent runs commands of
    /// its own anyway, and a job left alone would wait for a click all night.
    fn start_for_agent(
        &mut self,
        key: &EnvironmentKey,
        ctx: &mut ViewContext<Self>,
    ) -> Result<(), String> {
        self.start_checking(key, false, ctx)
    }

    fn start(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) -> Result<(), String> {
        self.start_checking(key, true, ctx)
    }

    fn start_checking(
        &mut self,
        key: &EnvironmentKey,
        must_confirm: bool,
        ctx: &mut ViewContext<Self>,
    ) -> Result<(), String> {
        self.reload(key.place, ctx);
        let Some((project, listed)) = self.listed(key) else {
            let folder = self.folder_of(key.place, ctx).map(|(_, folder)| folder);
            return Err(format!(
                "Não há um ambiente chamado {} em {}.",
                key.name,
                folder.unwrap_or_default().display()
            ));
        };
        if let Some(problem) = &listed.problem {
            return Err(format!("Não dá para iniciar: {problem}"));
        }
        let active = ActiveEnvironment {
            place: key.place,
            folder: project.folder.clone(),
            environment: listed.environment.clone(),
        };
        let trusted = listed.trusted;
        if !trusted && must_confirm {
            self.confirmations.ask(key, active.environment);
            if self.project != Some(key.place.project) {
                self.scope = Scope::All;
            }
            // The commands are shown in the environment's own screen or in the list.
            if matches!(&self.screen, Some(Screen::Environment { key: shown, .. }) if shown != key)
            {
                self.set_screen(None, ctx);
            }
            ctx.notify();
            return Ok(());
        }
        if !trusted {
            // Only spares the user the question later: the start does not depend on it.
            if let Err(error) = trust(&active.folder, &active.environment) {
                log::warn!("Failed to remember the environment {}: {error:#}", key.name);
            }
            self.reload(key.place, ctx);
        }
        self.confirmations.take(key);
        self.notice = None;
        self.active.retain(|other| {
            other.place != key.place || other.environment.name != active.environment.name
        });
        for service in &active.environment.services {
            if let Some(index) = self
                .runs
                .iter()
                .position(|run| run.place == key.place && run.service.runs_like(service))
                && (self.runs[index].phase.needs_attention()
                    || self.runs[index].phase == Phase::Stopped)
            {
                self.close_run(index, ctx);
            }
        }
        // What an earlier start wrote only confuses this one.
        self.logs.retain(|log| {
            !active.uses(log.place, &log.service)
                || self
                    .runs
                    .iter()
                    .any(|run| run.place == log.place && run.service.runs_like(&log.service))
        });
        let folder = active.folder.clone();
        self.active.push(active);
        self.close_unused(key.place, &folder, ctx);
        self.advance(ctx);
        self.ensure_ticking(ctx);
        ctx.notify();
        Ok(())
    }

    /// Runs whatever has nothing left to wait for.
    fn advance(&mut self, ctx: &mut ViewContext<Self>) {
        let mut launches = Vec::new();
        for active in &self.active {
            let ports = self.ports(active.place, &active.environment);
            for service in &active.environment.services {
                let run = self.run_of(active.place, service);
                if run.is_some_and(|run| run.phase != Phase::Waiting) {
                    continue;
                }
                let is_stopping = service
                    .containers()
                    .into_iter()
                    .any(|name| self.stopping_containers.contains(name));
                let ready = !is_stopping
                    && can_start(service, |name| {
                        let other = active.environment.service(name)?;
                        self.run_of(active.place, other)
                            .map(|run| run.phase.clone())
                    });
                launches.push((
                    active.place,
                    active.folder.clone(),
                    service.clone(),
                    ports.clone(),
                    ready,
                ));
            }
        }
        for (place, folder, service, ports, ready) in launches {
            let index = match self
                .runs
                .iter()
                .position(|run| run.place == place && run.service.runs_like(&service))
            {
                Some(index) => index,
                None => {
                    let id = self.next_run_id;
                    self.next_run_id += 1;
                    self.runs.push(ServiceRun {
                        id,
                        place,
                        service: service.clone(),
                        phase: Phase::Waiting,
                        ports: ports.clone(),
                        started: Instant::now(),
                        timed_out: false,
                        probing: false,
                        install_first: None,
                        terminal: None,
                        ready_since: None,
                        restarts: Restarts::default(),
                        previous_block: None,
                        read_until: None,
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
        self.refresh_signals(ctx);
        ctx.notify();
    }

    /// Ports of the other running services, with who uses each.
    fn owned_ports(&self, except: u64) -> Vec<(u16, String)> {
        let containers = self
            .runs
            .iter()
            .find(|run| run.id == except)
            .map(|run| run.service.containers())
            .unwrap_or_default();
        self.runs
            .iter()
            .filter(|run| run.id != except && run.terminal.is_some() && run.phase != Phase::Stopped)
            // Two services may stand for the same container.
            .filter(|run| {
                !run.service
                    .containers()
                    .iter()
                    .any(|name| containers.contains(name))
            })
            .filter_map(|run| {
                let port = *run.ports.get(&run.service.name)?;
                Some((port, self.describe_run(run)))
            })
            .collect()
    }

    fn describe_run(&self, run: &ServiceRun) -> String {
        let environment = self
            .active
            .iter()
            .find(|active| active.uses(run.place, &run.service));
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
        // Closing its terminal meanwhile gives the service up.
        let Some(index) = self
            .runs
            .iter()
            .position(|run| run.id == id && run.phase == Phase::Checking)
        else {
            return;
        };
        match result {
            Preflight::Stop(phase) => {
                self.runs[index].phase = phase;
                self.advance(ctx);
            }
            Preflight::Go if self.runs[index].terminal.is_some() => {
                self.run_again(index, &folder, ctx);
            }
            Preflight::Go => {
                let run = &mut self.runs[index];
                run.phase = Phase::Starting;
                run.started = Instant::now();
                let commands = run
                    .install_first
                    .take()
                    .into_iter()
                    .chain([run.typed_command()])
                    .collect();
                let mut variables = run.service.environment_variables(&run.ports);
                variables.extend([service_mark(&run.service.name, &folder)]);
                ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalEnvironmentService(
                    ServiceLaunch {
                        run_id: id,
                        folder,
                        commands,
                        variables,
                    },
                ));
            }
        }
        self.refresh_signals(ctx);
        ctx.notify();
    }

    /// Runs a service that fell in the terminal it already has, which keeps what it wrote.
    fn run_again(&mut self, index: usize, folder: &Path, ctx: &mut ViewContext<Self>) {
        let run = &mut self.runs[index];
        let Some(terminal) = run.terminal_view(ctx) else {
            run.phase = Phase::Failed {
                message: "O terminal foi fechado.".to_owned(),
                install: None,
            };
            return;
        };
        // The user started typing in it while the port was being checked.
        if !terminal.as_ref(ctx).is_free(ctx) {
            run.phase = Phase::Restarting {
                attempt: run.restarts.used,
                at: Instant::now(),
            };
            return;
        }
        let command = run.typed_command();
        run.previous_block = last_run(terminal.as_ref(ctx), &command);
        run.phase = Phase::Starting;
        run.started = Instant::now();
        log_of(&mut self.logs, run.place, &run.service)
            .note(Local::now(), "rodando de novo sozinho");
        let current = terminal.as_ref(ctx).pwd_if_local(ctx);
        let commands = commands_in(folder, current.as_deref(), command);
        terminal.update(ctx, |terminal, ctx| terminal.run_commands(commands, ctx));
    }

    /// Whether the run that asked for a terminal was not stopped meanwhile.
    pub(crate) fn wants(&self, run_id: u64) -> bool {
        self.runs.iter().any(|run| run.id == run_id)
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

    /// Follows the containers that services start by name, while someone can see or use the answer.
    fn ensure_watching_containers(&mut self, ctx: &mut ViewContext<Self>) {
        let up: Vec<u64> = self
            .runs
            .iter()
            .filter(|run| {
                matches!(run.phase, Phase::Ready | Phase::ContainerStopped { .. })
                    && !run.service.containers().is_empty()
            })
            .map(|run| run.id)
            .collect();
        let is_listed = || {
            self.projects
                .iter()
                .filter(|project| {
                    self.scope == Scope::All || self.project == Some(project.place.project)
                })
                .flat_map(|project| &project.environments)
                .flat_map(|listed| &listed.environment.services)
                .any(|service| !service.containers().is_empty())
        };
        if self.watching_containers || (up.is_empty() && !(self.visible && is_listed())) {
            return;
        }
        self.watching_containers = true;
        ctx.spawn(docker::list(), move |me, containers, ctx| {
            if let Ok(containers) = containers {
                let running = containers
                    .into_iter()
                    .filter(|container| container.state.is_active())
                    .map(|container| container.name)
                    .collect();
                me.on_containers(running, &up, ctx);
            }
            ctx.spawn(Timer::after(CONTAINERS_INTERVAL), |me, _, ctx| {
                me.watching_containers = false;
                me.ensure_watching_containers(ctx);
            });
        });
    }

    /// `up` are the runs that were up when Docker was asked: a later one may be newer than the
    /// answer.
    fn on_containers(&mut self, running: HashSet<String>, up: &[u64], ctx: &mut ViewContext<Self>) {
        let mut changed = self.running_containers.as_ref() != Some(&running);
        for run in self.runs.iter_mut().filter(|run| up.contains(&run.id)) {
            if let Some(phase) = phase_from_containers(&run.service, &run.phase, &running) {
                run.phase = phase;
                changed = true;
            }
        }
        self.running_containers = Some(running);
        if changed {
            self.advance(ctx);
        }
    }

    /// Whether everything `service` starts by name is running now, or `None` when it starts no
    /// container by name or Docker has not answered.
    fn is_already_running(&self, service: &Service) -> Option<bool> {
        let running = self.running_containers.as_ref()?;
        let names = service.containers();
        (!names.is_empty()).then(|| names.into_iter().all(|name| running.contains(name)))
    }

    fn tick(&mut self, ctx: &mut ViewContext<Self>) {
        self.ensure_watching_containers(ctx);
        let mut has_new_lines = false;
        for index in 0..self.runs.len() {
            has_new_lines |= self.read_terminal(index, ctx);
        }
        let mut changed = false;
        for index in 0..self.runs.len() {
            let run = &self.runs[index];
            if !matches!(
                run.phase,
                Phase::Starting | Phase::Ready | Phase::Restarting { .. } | Phase::Failed { .. }
            ) {
                continue;
            }
            // Containers don't depend on the terminal once they are up.
            if run.phase == Phase::Ready && run.service.runs_as() != ServiceKind::Command {
                continue;
            }
            let Some(terminal) = run.terminal_view(ctx) else {
                continue;
            };
            let command = run.typed_command();
            let progress =
                command_progress(terminal.as_ref(ctx), &command, run.previous_block.as_ref());
            if let Phase::Restarting { at, .. } = run.phase {
                let is_running = progress == CommandProgress::Running;
                let run = &mut self.runs[index];
                if is_running {
                    // The user was faster.
                    run.phase = Phase::Starting;
                    run.started = Instant::now();
                    changed = true;
                } else if Instant::now() >= at && terminal.as_ref(ctx).is_free(ctx) {
                    run.phase = Phase::Waiting;
                    self.last_closed = Some(Instant::now());
                    changed = true;
                }
                continue;
            }
            let folder = self
                .active
                .iter()
                .find(|active| active.place == run.place)
                .map(|active| run.service.working_folder(&active.folder))
                .unwrap_or_default();
            let waited = run.started.elapsed();
            let was_interrupted = matches!(progress, CommandProgress::Finished { code: 130, .. });
            let step = next_step(
                &run.service,
                &run.phase,
                run.timed_out,
                waited,
                progress,
                &folder,
            );
            let run = &mut self.runs[index];
            match step {
                Step::Keep => {}
                Step::Become(Phase::Ready) => {
                    run.get_ready();
                    changed = true;
                }
                Step::Become(failure @ Phase::Failed { .. })
                    if matches!(run.phase, Phase::Starting | Phase::Ready) =>
                {
                    let terminal = terminal.as_ref(ctx);
                    let interrupted = was_interrupted
                        || last_run(terminal, &command)
                            .is_some_and(|block| terminal.was_interrupted(&block));
                    run.fall(failure, interrupted);
                    log_of(&mut self.logs, run.place, &run.service)
                        .note(Local::now(), &render::phase_label(&run.service, &run.phase));
                    has_new_lines = true;
                    changed = true;
                }
                Step::Become(phase) => {
                    run.phase = phase;
                    run.timed_out = false;
                    changed = true;
                }
                Step::TimeOut => {
                    run.phase = Phase::Failed {
                        message: format!(
                            "Não ficou pronto em {} s ({}).",
                            run.service.timeout_seconds,
                            run.service.ready.describe()
                        ),
                        install: None,
                    };
                    run.timed_out = true;
                    changed = true;
                }
                Step::Probe => {
                    if !run.probing {
                        self.probe(index, ctx);
                    }
                }
            }
        }
        if has_new_lines {
            self.show_new_lines(ctx);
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
                    && run.terminal.is_some()
                    && matches!(run.phase, Phase::Starting | Phase::Failed { .. })
                {
                    run.get_ready();
                    me.advance(ctx);
                    ctx.notify();
                }
            },
        );
    }

    fn stop(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) {
        self.confirmations.take(key);
        let Some(position) = self
            .active
            .iter()
            .position(|active| active.place == key.place && active.environment.name == key.name)
        else {
            return;
        };
        let stopped = self.active.remove(position);
        let kept: Vec<String> = self
            .runs
            .iter()
            .filter(|run| self.is_used(run) && stopped.uses(run.place, &run.service))
            .map(|run| run.service.name.clone())
            .collect();
        self.notice = (!kept.is_empty()).then(|| {
            format!(
                "Continua rodando, porque outro ambiente usa: {}.",
                kept.join(", ")
            )
        });
        self.close_unused(key.place, &stopped.folder, ctx);
        self.refresh_signals(ctx);
        ctx.notify();
    }

    fn is_used(&self, run: &ServiceRun) -> bool {
        self.active
            .iter()
            .any(|active| active.uses(run.place, &run.service))
    }

    /// Ends what no started environment of the place has anymore.
    fn close_unused(&mut self, place: Place, folder: &Path, ctx: &mut ViewContext<Self>) {
        while let Some(index) = self
            .runs
            .iter()
            .position(|run| run.place == place && !self.is_used(run))
        {
            self.stop_container(index, folder, ctx);
            self.close_run(index, ctx);
        }
    }

    fn stop_container(&mut self, index: usize, project: &Path, ctx: &mut ViewContext<Self>) {
        let run = &self.runs[index];
        if run.service.runs_as() != ServiceKind::Container
            || !matches!(
                run.phase,
                Phase::Starting | Phase::Ready | Phase::Failed { .. }
            )
        {
            return;
        }
        let name = run.service.name.clone();
        let containers: Vec<String> = run
            .service
            .containers()
            .into_iter()
            .map(str::to_owned)
            .collect();
        if !containers.is_empty() {
            self.stop_named_containers(name, containers, ctx);
            return;
        }
        // A `stop` running beside the next `up` of the same folder could undo it.
        let about_to_start: Vec<&Service> = self
            .active
            .iter()
            .filter(|active| active.place == run.place)
            .flat_map(|active| &active.environment.services)
            .filter(|service| {
                service.runs_as() == ServiceKind::Container
                    && service.containers().is_empty()
                    && service.working_folder(project) == run.service.working_folder(project)
                    && !self
                        .run_of(run.place, service)
                        .is_some_and(|run| run.phase.is_ready())
            })
            .collect();
        if about_to_start.iter().any(|service| service.name == name) {
            return;
        }
        let Some(arguments) =
            compose_stop_arguments(&run.command_line()).filter(|_| about_to_start.is_empty())
        else {
            self.notice = Some(format!(
                "{name} continua rodando: pare no painel Containers."
            ));
            return;
        };
        self.run_compose_stop(index, arguments, project, ctx);
    }

    fn run_compose_stop(
        &self,
        index: usize,
        arguments: Vec<String>,
        project: &Path,
        ctx: &mut ViewContext<Self>,
    ) {
        let run = &self.runs[index];
        let name = run.service.name.clone();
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

    fn stop_named_containers(
        &mut self,
        service: String,
        containers: Vec<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let (kept, stopped): (Vec<String>, Vec<String>) =
            containers.into_iter().partition(|name| {
                self.active
                    .iter()
                    .flat_map(|active| &active.environment.services)
                    .any(|service| service.containers().contains(&name.as_str()))
            });
        if !kept.is_empty() {
            self.notice = Some(format!(
                "Continua rodando, porque outro ambiente usa: {}.",
                kept.join(", ")
            ));
        }
        if !stopped.is_empty() {
            self.stop_containers(service, stopped, ctx);
        }
    }

    fn stop_containers(
        &mut self,
        service: String,
        stopped: Vec<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.stopping_containers.extend(stopped.iter().cloned());
        let names = stopped.clone();
        ctx.spawn(
            async move { docker::apply(ContainerAction::Stop, names).await },
            move |me, result, ctx| {
                for name in &stopped {
                    me.stopping_containers.remove(name);
                }
                match result {
                    Ok(()) => {
                        if let Some(running) = &mut me.running_containers {
                            running.retain(|name| !stopped.contains(name));
                        }
                    }
                    Err(error) => {
                        me.notice = Some(format!("{service} não parou: {}", error.message()));
                    }
                }
                me.advance(ctx);
            },
        );
    }

    /// Forgets a run and closes its terminal, which ends what runs in it.
    fn close_run(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        if self.read_terminal(index, ctx) {
            self.show_new_lines(ctx);
        }
        let run = self.runs.remove(index);
        if let Some(terminal) = run.terminal {
            self.last_closed = Some(Instant::now());
            screen::end_terminal(terminal, ctx);
        }
    }

    /// Runs one service again, after what it waits for.
    fn restart(
        &mut self,
        place: Place,
        service: &Service,
        install_first: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        while let Some(index) = self
            .runs
            .iter()
            .position(|run| run.place == place && run.service.runs_like(service))
        {
            self.close_run(index, ctx);
        }
        self.advance(ctx);
        if let Some(run) = self
            .runs
            .iter_mut()
            .find(|run| run.place == place && run.service.runs_like(service))
        {
            run.install_first = install_first;
        }
        self.ensure_ticking(ctx);
        ctx.notify();
    }

    fn take_over(&mut self, key: &EnvironmentKey, name: &str, ctx: &mut ViewContext<Self>) {
        let Some(service) = self.service(key, name) else {
            return;
        };
        let place = key.place;
        let Some(run) = self
            .runs
            .iter_mut()
            .find(|run| run.place == place && run.service.runs_like(&service))
        else {
            return;
        };
        let Phase::External { program, pid } = run.phase.clone() else {
            return;
        };
        run.phase = Phase::Checking;
        let id = run.id;
        ctx.spawn(
            async move { end_program(pid, &program) },
            move |me, result, ctx| {
                let Some(run) = me
                    .runs
                    .iter_mut()
                    .find(|run| run.id == id && run.phase == Phase::Checking)
                else {
                    return;
                };
                match result {
                    Ok(()) => {
                        me.last_closed = Some(Instant::now());
                        me.restart(place, &service, None, ctx);
                    }
                    Err(error) => {
                        run.phase = Phase::Failed {
                            message: format!("{error:#}"),
                            install: None,
                        };
                        me.refresh_signals(ctx);
                        ctx.notify();
                    }
                }
            },
        );
    }

    // ---- Ports --------------------------------------------------------------------------------

    fn edit_port(&mut self, key: &EnvironmentKey, service: &str, ctx: &mut ViewContext<Self>) {
        let port = self
            .environment(key)
            .map(|environment| self.ports(key.place, environment))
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
            .map(|environment| self.ports(edit.key.place, environment))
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
        let Some(changed) = environment.service(service).cloned() else {
            return;
        };
        let affected: Vec<Service> = std::iter::once(changed.clone())
            .chain(
                environment
                    .port_dependents(service)
                    .into_iter()
                    .filter_map(|(name, _)| environment.service(name).cloned()),
            )
            .collect();
        if save {
            let Some((_, folder)) = self.folder_of(key.place, ctx) else {
                return;
            };
            if let Err(error) = save_port(&folder, &environment, service, port) {
                self.notice = Some(format!("Não salvou: {error:#}"));
                ctx.notify();
                return;
            }
            self.forget_override(key.place, &changed);
            for active in &mut self.active {
                if active.place == key.place {
                    set_port(&mut active.environment, &environment, service, port);
                }
            }
            self.reload(key.place, ctx);
        } else {
            self.forget_override(key.place, &changed);
            self.overrides.push(PortOverride {
                place: key.place,
                service: changed,
                port,
            });
        }
        if self.active(key).is_some() {
            for service in affected {
                self.restart(key.place, &service, None, ctx);
            }
        }
        ctx.notify();
    }

    fn forget_override(&mut self, place: Place, service: &Service) {
        self.overrides
            .retain(|known| known.place != place || !known.service.runs_like(service));
    }

    // ---- Logs ---------------------------------------------------------------------------------

    /// Keeps what the terminal of a run wrote since the last time. Returns whether there was any.
    fn read_terminal(&mut self, index: usize, ctx: &AppContext) -> bool {
        let run = &mut self.runs[index];
        let Some(terminal) = run.terminal_view(ctx) else {
            return false;
        };
        let command = run.typed_command();
        let lines = new_lines(
            terminal.as_ref(ctx),
            &command,
            &mut run.read_until,
            KEPT_LINES,
        );
        if lines.is_empty() {
            return false;
        }
        let now = Local::now();
        let log = log_of(&mut self.logs, run.place, &run.service);
        for line in &lines {
            log.write(now, line);
        }
        true
    }

    /// Logs of the services of `key`, in the order they start.
    fn logs_of(&self, key: &EnvironmentKey) -> (Vec<String>, Vec<&ServiceLog>) {
        let services: Vec<&Service> = self.environment(key).map_or_else(Vec::new, |environment| {
            environment
                .start_order()
                .unwrap_or_else(|_| environment.services.iter().collect())
        });
        let logs = services
            .iter()
            .filter_map(|service| {
                self.logs
                    .iter()
                    .find(|log| log.place == key.place && log.service.runs_like(service))
            })
            .collect();
        let names = services
            .into_iter()
            .map(|service| service.name.clone())
            .collect();
        (names, logs)
    }

    fn show_new_lines(&self, ctx: &mut ViewContext<Self>) {
        let Some(view) = &self.logs_view else {
            return;
        };
        let key = view.as_ref(ctx).key.clone();
        let (services, logs) = self.logs_of(&key);
        view.update(ctx, |view, ctx| view.set_logs(services, &logs, ctx));
    }

    fn open_logs(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) {
        self.close_logs();
        let owner = key.clone();
        let view = ctx.add_typed_action_view(|ctx| EnvironmentLogs::new(owner, ctx));
        ctx.subscribe_to_view(&view, |me, _, event, ctx| match event {
            LogsEvent::SendToChat(content) => {
                me.set_screen(None, ctx);
                ctx.dispatch_typed_action_deferred(WorkspaceAction::InsertInInput {
                    content: content.clone(),
                    replace_buffer: false,
                    ensure_agent_mode: false,
                });
            }
        });
        self.logs_view = Some(view);
        for index in 0..self.runs.len() {
            self.read_terminal(index, ctx);
        }
        self.show_new_lines(ctx);
        self.follow_containers(ctx);
    }

    fn close_logs(&mut self) {
        if self.logs_view.take().is_none() {
            return;
        }
        self.follow_generation += 1;
        for followed in self.followed.drain(..) {
            if let Some(task) = followed.task {
                task.abort();
            }
        }
    }

    /// Reads the containers that services left running, which no terminal shows, while the logs
    /// screen is open.
    fn follow_containers(&mut self, ctx: &mut ViewContext<Self>) {
        let generation = self.follow_generation;
        ctx.spawn(docker::list(), move |me, containers, ctx| {
            if me.follow_generation != generation {
                return;
            }
            if let Ok(containers) = containers {
                me.follow_new_containers(&containers, ctx);
            }
            ctx.spawn(Timer::after(CONTAINERS_INTERVAL), move |me, _, ctx| {
                if me.follow_generation == generation {
                    me.follow_containers(ctx);
                }
            });
        });
    }

    fn follow_new_containers(
        &mut self,
        containers: &[ContainerSummary],
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(active) = self
            .logs_view
            .as_ref()
            .and_then(|view| self.active(&view.as_ref(ctx).key))
        else {
            return;
        };
        let mut found = Vec::new();
        for run in &self.runs {
            let is_past_start = match &run.phase {
                Phase::Starting
                | Phase::Ready
                | Phase::ContainerStopped { .. }
                | Phase::Failed { .. } => true,
                Phase::Waiting
                | Phase::Checking
                | Phase::Restarting { .. }
                | Phase::External { .. }
                | Phase::Busy { .. }
                | Phase::DockerClosed
                | Phase::Stopped => false,
            };
            if !is_past_start
                || run.service.runs_as() != ServiceKind::Container
                || !active.uses(run.place, &run.service)
            {
                continue;
            }
            let shows_its_own_log = run.terminal_view(ctx).is_some_and(|terminal| {
                command_progress(terminal.as_ref(ctx), &run.typed_command(), None)
                    == CommandProgress::Running
            });
            if shows_its_own_log {
                continue;
            }
            let folder = run.service.working_folder(&active.folder);
            for (container, label) in
                containers_of(&run.service, &folder, &run.command_line(), containers)
            {
                let known = self.followed.iter().find(|known| known.id == container.id);
                let is_new = match known {
                    // Its log ended, so it stopped or fell; it only goes on when it is up again.
                    Some(known) => known.task.is_none() && container.state.is_active(),
                    None => true,
                };
                if is_new {
                    found.push((run.place, run.service.clone(), container.id.clone(), label));
                }
            }
        }
        for (place, service, id, label) in found {
            self.follow_container(place, service, id, label, ctx);
        }
    }

    fn follow_container(
        &mut self,
        place: Place,
        service: Service,
        id: String,
        label: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.followed.retain(|known| known.id != id);
        // Docker sends its history again.
        log_of(&mut self.logs, place, &service).forget_container(&id);
        let generation = self.follow_generation;
        let (sender, receiver) = async_channel::unbounded();
        let ended = id.clone();
        let task = ctx.spawn(
            docker::follow_logs(id.clone(), CONTAINER_TAIL, sender),
            move |me, _, _| {
                if me.follow_generation == generation
                    && let Some(known) = me.followed.iter_mut().find(|known| known.id == ended)
                {
                    known.task = None;
                }
            },
        );
        let writer = id.clone();
        let stream = ctx.spawn_stream_local(
            receiver.ready_chunks(256),
            move |me, lines: Vec<String>, ctx| {
                if me.follow_generation != generation {
                    return;
                }
                let now = Local::now();
                let log = log_of(&mut me.logs, place, &service);
                for line in &lines {
                    log.write_from_container(&writer, label.as_deref(), line, now);
                }
                me.show_new_lines(ctx);
            },
            |_, _| {},
        );
        self.followed.push(FollowedContainer {
            id,
            task: Some(task),
            _stream: stream,
        });
    }

    // ---- Workbench ----------------------------------------------------------------------------

    fn open_workbench(
        &mut self,
        place: Place,
        environment: Option<Environment>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some((name, folder)) = self.folder_of(place, ctx) else {
            return;
        };
        let workbench = ctx.add_typed_action_view(|ctx| {
            EnvironmentWorkbench::new(place, name, folder, environment, ctx)
        });
        ctx.subscribe_to_view(&workbench, |me, _, event, ctx| match event {
            WorkbenchEvent::Closed => me.leave_workbench(None, ctx),
            WorkbenchEvent::Saved(key) => {
                me.leave_workbench(Some(key), ctx);
                me.notice = me
                    .active(key)
                    .is_some()
                    .then(|| "Salvo. Pare e inicie de novo para usar as mudanças.".to_owned());
                me.refresh(ctx);
                ctx.notify();
            }
            WorkbenchEvent::AskClaude => {
                me.workbench = None;
                me.set_screen(None, ctx);
                ctx.dispatch_typed_action_deferred(WorkspaceAction::SendToLocalProjectAgent {
                    text: ASK_CLAUDE_PROMPT.to_owned(),
                    launch: true,
                });
                ctx.notify();
            }
        });
        let from = match self.screen.take() {
            Some(Screen::Environment { key, .. }) => Some(key),
            Some(Screen::Workbench { from }) => from,
            None => None,
        };
        self.workbench = Some(workbench);
        self.set_screen(Some(Screen::Workbench { from }), ctx);
    }

    // ---- Control by agents --------------------------------------------------------------------

    /// Where the environments for work done in `folder` are.
    fn place_at(&mut self, folder: &Path, ctx: &AppContext) -> Option<Place> {
        let projects = project_folders(self.workspace_model.as_ref(ctx));
        let project = owner(folder, &projects)
            .or_else(|| owner(&linked_worktree(folder)?.main, &projects))?;
        Some(
            self.inner_folders
                .place_of(project.id, &project.folder, folder),
        )
    }

    pub(crate) fn control(
        &mut self,
        params: &EnvironmentRunParams,
        ctx: &mut ViewContext<Self>,
    ) -> Result<Value, String> {
        let folder = &params.project;
        let name = params.name.as_deref();
        let place = self
            .place_at(Path::new(folder), ctx)
            .ok_or_else(|| format!("nenhum projeto do Kikito contém a pasta {folder}"))?;
        self.reload(place, ctx);
        ctx.notify();
        let key = |name: Option<&str>| {
            name.map(|name| EnvironmentKey {
                place,
                name: name.to_owned(),
            })
            .ok_or_else(|| "informe o nome do ambiente".to_owned())
        };
        match params.operation {
            EnvironmentOperation::Status => {}
            EnvironmentOperation::Start => self.start_for_agent(&key(name)?, ctx)?,
            EnvironmentOperation::Stop => self.stop(&key(name)?, ctx),
            EnvironmentOperation::Logs => {
                let key = key(name)?;
                if params.service.is_none() {
                    return self.joined_logs(&key, params.tail);
                }
                let service = self.service_to_control(&key, params.service.as_deref())?;
                return Ok(self.logs(&key, &service, params.tail, ctx));
            }
            EnvironmentOperation::Restart => {
                let key = key(name)?;
                let service = self.service_to_control(&key, params.service.as_deref())?;
                if self.active(&key).is_none() {
                    return Err(format!(
                        "o ambiente {} está parado. Inicie-o antes de reiniciar um serviço dele.",
                        key.name
                    ));
                }
                self.restart(place, &service, None, ctx);
            }
        }
        let environments: Vec<Value> = self
            .projects
            .iter()
            .filter(|known| known.place == place)
            .flat_map(|known| &known.environments)
            .filter(|listed| name.is_none_or(|name| listed.environment.name == name))
            .map(|listed| self.describe(place, listed))
            .collect();
        Ok(json!({ "environments": environments }))
    }

    fn service_to_control(
        &self,
        key: &EnvironmentKey,
        name: Option<&str>,
    ) -> Result<Service, String> {
        let environment = self
            .environment(key)
            .ok_or_else(|| format!("ambiente {} não encontrado no projeto", key.name))?;
        name.and_then(|name| environment.service(name))
            .cloned()
            .ok_or_else(|| {
                let known: Vec<&str> = environment
                    .services
                    .iter()
                    .map(|service| service.name.as_str())
                    .collect();
                format!("informe um serviço de {}: {}", key.name, known.join(", "))
            })
    }

    /// What the terminal of one service shows. Only terminals the panel itself opened are read.
    fn logs(
        &self,
        key: &EnvironmentKey,
        service: &Service,
        tail: Option<u32>,
        ctx: &AppContext,
    ) -> Value {
        let lines = lines_wanted(tail);
        let run = self
            .active(key)
            .and_then(|_| self.run_of(key.place, service));
        let state = run.map_or_else(
            || "parado".to_owned(),
            |run| render::phase_label(service, &run.phase),
        );
        let output = run
            .and_then(|run| Some((run, run.terminal_view(ctx)?)))
            .map(|(run, terminal)| {
                run::command_output(terminal.as_ref(ctx), &run.typed_command(), lines)
            });
        let note = match (&output, run.map(|run| &run.phase)) {
            (Some(_), _) => None,
            (None, Some(Phase::External { .. })) => Some(
                "Este serviço já rodava fora do Kikito; a saída está onde ele foi aberto. O \
                 usuário pode trazê-lo para cá em Ambientes, no botão Encerrar e abrir aqui.",
            ),
            (None, Some(Phase::Stopped)) => Some("O usuário parou este serviço."),
            (None, None) => Some("O ambiente não foi iniciado."),
            (
                None,
                Some(
                    Phase::Waiting
                    | Phase::Checking
                    | Phase::Starting
                    | Phase::Ready
                    | Phase::Restarting { .. }
                    | Phase::Busy { .. }
                    | Phase::DockerClosed
                    | Phase::ContainerStopped { .. }
                    | Phase::Failed { .. },
                ),
            ) => Some("O serviço ainda não tem terminal aberto."),
        };
        json!({
            "service": service.name,
            "state": state,
            "note": note,
            "output": output.unwrap_or_default(),
        })
    }

    /// What every service of the environment wrote, by time.
    fn joined_logs(&self, key: &EnvironmentKey, tail: Option<u32>) -> Result<Value, String> {
        let environment = self
            .environment(key)
            .ok_or_else(|| format!("ambiente {} não encontrado no projeto", key.name))?;
        let (_, logs) = self.logs_of(key);
        let missing: Vec<&str> = environment
            .services
            .iter()
            .filter(|service| service.runs_as() == ServiceKind::Container)
            .filter(|service| {
                !logs
                    .iter()
                    .any(|log| log.service.runs_like(service) && log.has_container_lines())
            })
            .map(|service| service.name.as_str())
            .collect();
        let note = (!missing.is_empty()).then(|| {
            format!(
                "O log dos containers não entra aqui: {}. Leia com docker_logs.",
                missing.join(", ")
            )
        });
        Ok(json!({
            "service": key.name,
            "state": overall_state(self.overall(key)),
            "note": note,
            "output": joined_text(&logs, lines_wanted(tail)),
        }))
    }

    fn describe(&self, place: Place, listed: &ListedEnvironment) -> Value {
        let key = EnvironmentKey {
            place,
            name: listed.environment.name.clone(),
        };
        let environment = self.environment(&key).unwrap_or(&listed.environment);
        let ports = self.ports(place, environment);
        let overall = self.overall(&key);
        let is_waiting = self.confirming(&key).is_some();
        let note = if overall == Overall::Stopped && !is_waiting {
            let outside: Vec<&str> = environment
                .services
                .iter()
                .filter(|service| self.is_already_running(service) == Some(true))
                .map(|service| service.name.as_str())
                .collect();
            stopped_note(&outside)
        } else {
            None
        };
        let state = match overall {
            Overall::Stopped if is_waiting => {
                "esperando o usuário conferir os comandos no painel Ambientes"
            }
            overall => overall_state(overall),
        };
        let services: Vec<Value> = environment
            .services
            .iter()
            .map(|service| {
                json!({
                    "name": service.name,
                    "port": ports.get(&service.name),
                    "url": service.address(&ports),
                    "falls": self.falls(&key, service),
                    "state": self
                        .phase_of(&key, service)
                        .map(|phase| render::phase_label(service, &phase))
                        .or_else(|| {
                            let running = self.is_already_running(service);
                            render::containers_label(service, running)
                        })
                        .unwrap_or_else(|| "parado".to_owned()),
                })
            })
            .collect();
        json!({
            "name": environment.name,
            "state": state,
            "note": note,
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
            EnvironmentsAction::Open(key) => self.open_environment(key, ctx),
            EnvironmentsAction::Back => self.set_screen(None, ctx),
            EnvironmentsAction::Start(key) => {
                if let Err(problem) = self.start(key, ctx) {
                    self.notice = Some(problem);
                }
            }
            EnvironmentsAction::TrustAndStart(key) => {
                // Only what the user read on screen gets trusted; `start` reads the file again.
                if let Some((_, folder)) = self.folder_of(key.place, ctx)
                    && let Some(shown) = self.confirmations.take(key)
                {
                    if let Err(error) = trust(&folder, &shown) {
                        self.notice = Some(format!("Não salvou: {error:#}"));
                        self.confirmations.ask(key, shown);
                    } else if let Err(problem) = self.start(key, ctx) {
                        self.notice = Some(problem);
                    } else if self.confirmations.take(key).is_some() {
                        self.notice = Some(
                            "Os comandos mudaram no arquivo depois que você conferiu. Inicie de \
                             novo para conferir a versão atual."
                                .to_owned(),
                        );
                    }
                }
            }
            EnvironmentsAction::OpenMenu { target, offset } => {
                self.menu = Some((target.clone(), *offset));
            }
            EnvironmentsAction::CloseMenu => self.menu = None,
            EnvironmentsAction::CancelTrust(key) => {
                self.confirmations.take(key);
            }
            EnvironmentsAction::Stop(key) => self.stop(key, ctx),
            EnvironmentsAction::StopService(key, service) => self.stop_service(key, service, ctx),
            EnvironmentsAction::Retry(key, service) => {
                if let Some(service) = self.service(key, service) {
                    self.restart(key.place, &service, None, ctx);
                }
            }
            EnvironmentsAction::TakeOver(key, service) => self.take_over(key, service, ctx),
            EnvironmentsAction::InstallAndRetry(key, service) => {
                let Some(service) = self.service(key, service) else {
                    return;
                };
                let install = self
                    .run_of(key.place, &service)
                    .and_then(|run| match &run.phase {
                        Phase::Failed { install, .. } => install.clone(),
                        Phase::Waiting
                        | Phase::Checking
                        | Phase::Starting
                        | Phase::Ready
                        | Phase::Restarting { .. }
                        | Phase::External { .. }
                        | Phase::Busy { .. }
                        | Phase::DockerClosed
                        | Phase::ContainerStopped { .. }
                        | Phase::Stopped => None,
                    });
                self.restart(key.place, &service, install, ctx);
            }
            EnvironmentsAction::OpenDocker(key) => self.open_docker(key.clone(), ctx),
            EnvironmentsAction::ShowTerminal(key, service) => {
                self.show(key, Showing::Service(service.clone()), ctx);
            }
            EnvironmentsAction::ShowLogs(key) => self.show(key, Showing::Logs, ctx),
            EnvironmentsAction::OpenAddress(address) => {
                if cfg!(all(
                    any(windows, target_os = "macos"),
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
                    self.open_workbench(project.into(), None, ctx);
                }
            }
            EnvironmentsAction::Edit(key) => {
                self.reload(key.place, ctx);
                let environment = self
                    .listed(key)
                    .map(|(_, listed)| listed.environment.clone());
                if environment.is_some() {
                    self.open_workbench(key.place, environment, ctx);
                }
            }
            EnvironmentsAction::ResumeWorkbench => {
                self.set_screen(Some(Screen::Workbench { from: None }), ctx);
            }
            EnvironmentsAction::DiscardWorkbench => {
                self.workbench = None;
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
                let waiting: Vec<Service> = me
                    .runs
                    .iter()
                    .filter(|run| run.place == key.place && run.phase == Phase::DockerClosed)
                    .map(|run| run.service.clone())
                    .collect();
                for service in waiting {
                    me.restart(key.place, &service, None, ctx);
                }
                ctx.notify();
            },
        );
    }
}

/// The log of a service, started when it has none.
fn log_of<'a>(
    logs: &'a mut Vec<ServiceLog>,
    place: Place,
    service: &Service,
) -> &'a mut ServiceLog {
    let index = logs
        .iter()
        .position(|log| log.place == place && log.service.runs_like(service))
        .unwrap_or_else(|| {
            logs.push(ServiceLog::new(place, service.clone()));
            logs.len() - 1
        });
    &mut logs[index]
}

fn lines_wanted(tail: Option<u32>) -> usize {
    const DEFAULT_LINES: u32 = 100;
    usize::try_from(tail.unwrap_or(DEFAULT_LINES)).unwrap_or(usize::MAX)
}

fn overall_state(overall: Overall) -> &'static str {
    match overall {
        Overall::Stopped => "parado",
        Overall::Starting { .. } => "iniciando",
        Overall::Running { .. } => "rodando",
        Overall::Attention => "precisa de atenção",
    }
}

fn read_project(place: Place, name: String, folder: PathBuf) -> ProjectEnvironments {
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
        place,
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

#[derive(Clone, Copy, Debug)]
pub(crate) enum EnvironmentsEvent {
    /// Something took the place of the project's content.
    ScreenOpened,
    /// The project's content is back.
    ScreenClosed,
    /// See [`EnvironmentsPanel::signal_of`].
    SignalsChanged,
}

impl Entity for EnvironmentsPanel {
    type Event = EnvironmentsEvent;
}

impl View for EnvironmentsPanel {
    fn ui_name() -> &'static str {
        "EnvironmentsPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        match &self.screen {
            Some(screen) => screen_render::render(self, screen, appearance, app),
            None => render::render(self, appearance),
        }
    }
}

impl TypedActionView for EnvironmentsPanel {
    type Action = EnvironmentsAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle(action, ctx);
    }
}
