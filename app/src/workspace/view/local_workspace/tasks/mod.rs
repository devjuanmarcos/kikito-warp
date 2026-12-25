//! The "Tarefas" side panel: tests, checks, builds and other scripts of the project as buttons,
//! each in a terminal of its own, with the option of running again when a file is saved.

mod host;
mod render;
mod run;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use instant::Instant;
use kikito_environments::{
    SavedFiles, TaskFile, TaskKind, TaskTrust, find_tasks, is_watched, reread_tasks, task_trust,
    trust_tasks, trusted_tasks,
};
use notify_debouncer_full::notify::{RecursiveMode, WatchFilter};
use warpui::r#async::Timer;
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, EntityId, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};
use watcher::{BulkFilesystemWatcher, BulkFilesystemWatcherEvent};

pub(crate) use self::run::TaskLaunch;
use self::run::{Observed, Phase, Repeat, Step, TaskRun, TaskTerminal, next_step, task_in};
use super::environments::{
    CommandProgress, close_terminal, command_progress, commands_in, interrupt_terminal, last_run,
};
use crate::appearance::Appearance;
use crate::local_workspace::model::WorkspaceModel;
use crate::pane_group::PaneGroup;
use crate::terminal::TerminalView;
use crate::workspace::action::WorkspaceAction;

const TICK: Duration = Duration::from_millis(500);
/// How long files stay quiet before tasks repeat: editors and "save all" write several at once.
const QUIET: Duration = Duration::from_millis(600);
const WATCHER_DEBOUNCE: Duration = Duration::from_millis(300);

/// A task of one project. The command tells apart tasks with the same name in the same file.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct TaskId {
    /// Path of the file that declares it, relative to the project.
    file: String,
    command: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Goal {
    Run,
    Repeat,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TasksAction {
    Close,
    Refresh,
    Filter(Option<TaskKind>),
    Run(TaskId),
    Stop(TaskId),
    ToggleRepeat(TaskId),
    /// Agrees to run what the file says now.
    Trust,
    CancelQuestion,
    ShowTerminal(TaskId),
    HideTerminal,
}

/// Waits for the user to read what is about to run.
struct Question {
    task: TaskId,
    goal: Goal,
    /// They agreed to other commands of this file before.
    changed: bool,
}

/// Follows the files of a project while one of its tasks repeats.
struct Watch {
    /// Watches until it is dropped.
    _watcher: ModelHandle<BulkFilesystemWatcher>,
    saved: Arc<Mutex<SavedFiles>>,
    pending: HashSet<PathBuf>,
    /// Tells the last change apart, which is the one that counts the quiet time.
    changes: usize,
}

pub(crate) enum TasksEvent {
    /// What had the keyboard is no longer drawn.
    FocusReleased,
}

pub(crate) struct TasksPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    project: Option<PathBuf>,
    files: Vec<TaskFile>,
    loading: bool,
    /// Tells late answers about another project apart.
    generation: usize,
    filter: Option<TaskKind>,
    question: Option<Question>,
    error: Option<String>,
    /// Of every project: they go on when another one is selected.
    runs: Vec<TaskRun>,
    repeats: Vec<Repeat>,
    watches: HashMap<PathBuf, Watch>,
    /// Run whose terminal is drawn.
    shown: Option<u64>,
    next_run_id: u64,
    ticking: bool,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl TasksPanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let project = selected_folder(workspace_model.as_ref(ctx));
        Self {
            workspace_model,
            visible: false,
            project,
            files: Vec::new(),
            loading: false,
            generation: 0,
            filter: None,
            question: None,
            error: None,
            runs: Vec::new(),
            repeats: Vec::new(),
            watches: HashMap::new(),
            shown: None,
            next_run_id: 0,
            ticking: false,
            width: resizable_state_handle(460.),
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        if !visible {
            self.release_focus(ctx);
        }
        self.visible = visible;
        self.question = None;
        self.error = None;
        if visible {
            self.refresh(ctx);
        }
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
        let project = selected_folder(self.workspace_model.as_ref(ctx));
        if self.project == project {
            return;
        }
        self.release_focus(ctx);
        self.project = project;
        self.generation += 1;
        self.files.clear();
        self.loading = false;
        self.question = None;
        self.error = None;
        self.shown = None;
        if self.visible {
            self.refresh(ctx);
        }
        ctx.notify();
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(project) = self.project.clone().filter(|_| !self.loading) else {
            return;
        };
        self.loading = true;
        let generation = self.generation;
        ctx.spawn(
            async move { find_tasks(&project) },
            move |me, files, ctx| {
                if me.generation == generation {
                    me.loading = false;
                    me.files = files;
                    ctx.notify();
                }
            },
        );
    }

    fn file(&self, path: &str) -> Option<&TaskFile> {
        self.files.iter().find(|file| file.path == path)
    }

    /// The last run of a task of the selected project.
    fn run_of(&self, task: &TaskId) -> Option<&TaskRun> {
        self.project_runs().find(|run| run.task == *task)
    }

    fn project_runs(&self) -> impl Iterator<Item = &TaskRun> {
        self.runs
            .iter()
            .filter(|run| Some(&run.project) == self.project.as_ref())
    }

    fn project_repeats(&self) -> impl Iterator<Item = &Repeat> {
        self.repeats
            .iter()
            .filter(|repeat| Some(&repeat.project) == self.project.as_ref())
    }

    fn repeat_of(&self, task: &TaskId) -> Option<&Repeat> {
        self.project_repeats().find(|repeat| repeat.task == *task)
    }

    // ---- What the user asks for ---------------------------------------------------------------

    /// Reads the file again, so what runs is what the user agreed to and not what is on screen.
    fn ask(&mut self, task: TaskId, goal: Goal, ctx: &mut ViewContext<Self>) {
        let (Some(project), Some(file)) = (self.project.clone(), self.file(&task.file).cloned())
        else {
            return;
        };
        self.question = None;
        self.error = None;
        let generation = self.generation;
        ctx.spawn(
            async move {
                let now = reread_tasks(&project, &file);
                let trust = now
                    .as_ref()
                    .map(|now| task_trust(&trusted_tasks(&project), now));
                (now, trust)
            },
            move |me, (file, trust), ctx| {
                if me.generation != generation {
                    return;
                }
                let Some((file, trust)) = file.zip(trust) else {
                    me.lose_task(ctx);
                    return;
                };
                me.update_file(&file);
                if task_in(&file, &task).is_none() {
                    me.lose_task(ctx);
                    return;
                }
                match trust {
                    TaskTrust::Trusted => me.go(&task, goal, &file, ctx),
                    TaskTrust::Unknown | TaskTrust::Changed => {
                        me.question = Some(Question {
                            task,
                            goal,
                            changed: trust == TaskTrust::Changed,
                        });
                    }
                }
                ctx.notify();
            },
        );
    }

    fn lose_task(&mut self, ctx: &mut ViewContext<Self>) {
        self.error = Some("Esta tarefa não está mais no arquivo do projeto.".to_owned());
        self.refresh(ctx);
        ctx.notify();
    }

    fn update_file(&mut self, file: &TaskFile) {
        if let Some(known) = self.files.iter_mut().find(|known| known.path == file.path) {
            known.clone_from(file);
        }
    }

    /// Saves that the user agreed to the file as it is on screen, and goes on.
    fn trust(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(question) = self.question.take() else {
            return;
        };
        let (Some(project), Some(shown)) = (
            self.project.clone(),
            self.file(&question.task.file).cloned(),
        ) else {
            return;
        };
        let generation = self.generation;
        ctx.spawn(
            async move { trust_tasks(&project, &shown) },
            move |me, saved, ctx| {
                if me.generation != generation {
                    return;
                }
                match saved {
                    // It asks again when the file changed while the question was open.
                    Ok(()) => me.ask(question.task, question.goal, ctx),
                    Err(error) => me.error = Some(format!("{error:#}")),
                }
                ctx.notify();
            },
        );
    }

    fn go(&mut self, task: &TaskId, goal: Goal, file: &TaskFile, ctx: &mut ViewContext<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        match goal {
            Goal::Run => {
                let id = self.start(&project, task, file, ctx);
                self.show(id, ctx);
            }
            Goal::Repeat => {
                self.repeats
                    .retain(|repeat| repeat.project != project || repeat.task != *task);
                self.repeats
                    .push(Repeat::new(project, task.clone(), file.clone()));
                self.update_watches(ctx);
            }
        }
    }

    fn toggle_repeat(&mut self, task: &TaskId, ctx: &mut ViewContext<Self>) {
        let is_on = self
            .repeat_of(task)
            .is_some_and(|repeat| repeat.paused.is_none());
        if !is_on {
            self.ask(task.clone(), Goal::Repeat, ctx);
            return;
        }
        let project = self.project.clone();
        self.repeats
            .retain(|repeat| Some(&repeat.project) != project.as_ref() || repeat.task != *task);
        self.update_watches(ctx);
        ctx.notify();
    }

    // ---- Runs ---------------------------------------------------------------------------------

    /// Runs the task, ending the run that is still going first. Returns the run's id.
    fn start(
        &mut self,
        project: &Path,
        task: &TaskId,
        file: &TaskFile,
        ctx: &mut ViewContext<Self>,
    ) -> Option<u64> {
        let name = task_in(file, task)?.name.clone();
        let known = self
            .runs
            .iter()
            .position(|run| run.project == project && run.task == *task);
        let index = known.unwrap_or_else(|| {
            self.next_run_id += 1;
            self.runs.push(TaskRun {
                id: self.next_run_id,
                project: project.to_path_buf(),
                task: task.clone(),
                name,
                folder: file.folder.clone(),
                phase: Phase::TerminalClosed,
                started: Instant::now(),
                stopping_since: Instant::now(),
                interruptions: 0,
                previous_block: None,
                terminal: None,
            });
            self.runs.len() - 1
        });
        let run = &mut self.runs[index];
        match run.phase {
            // The command was not typed yet, so it will see the files as they are.
            Phase::Starting => {}
            Phase::Running | Phase::Stopping { .. } => run.stop(true),
            Phase::Passed { .. }
            | Phase::Failed { .. }
            | Phase::Interrupted
            | Phase::TerminalClosed => self.run_in_terminal(index, ctx),
        }
        let id = self.runs[index].id;
        self.tick(ctx);
        ctx.notify();
        Some(id)
    }

    /// Types the command in the terminal of the run, or opens one when it has none to use.
    fn run_in_terminal(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let run = &mut self.runs[index];
        let Some(terminal) = run.terminal_view(ctx) else {
            self.open_terminal(index, ctx);
            return;
        };
        if !terminal.as_ref(ctx).is_free(ctx) {
            self.error = Some(format!(
                "O terminal de {} está ocupado com outro comando ou com texto digitado.",
                run.name
            ));
            return;
        }
        run.previous_block = last_run(terminal.as_ref(ctx), &run.task.command);
        run.phase = Phase::Starting;
        run.started = Instant::now();
        let current = terminal.as_ref(ctx).pwd_if_local(ctx);
        let commands = commands_in(&run.folder, current.as_deref(), run.task.command.clone());
        terminal.update(ctx, |terminal, ctx| terminal.run_commands(commands, ctx));
    }

    fn open_terminal(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let run = &mut self.runs[index];
        run.phase = Phase::Starting;
        run.started = Instant::now();
        run.previous_block = None;
        run.terminal = None;
        ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalTaskTerminal(TaskLaunch {
            run_id: run.id,
            folder: run.folder.clone(),
            command: run.task.command.clone(),
        }));
    }

    fn stop(&mut self, task: &TaskId, ctx: &mut ViewContext<Self>) {
        let Some(id) = self.run_of(task).map(|run| run.id) else {
            return;
        };
        if let Some(run) = self.runs.iter_mut().find(|run| run.id == id)
            && run.phase.is_active()
        {
            if run.terminal.is_some() {
                run.stop(false);
            } else {
                run.phase = Phase::Interrupted;
            }
        }
        self.tick(ctx);
        ctx.notify();
    }

    fn ensure_ticking(&mut self, ctx: &mut ViewContext<Self>) {
        if self.ticking || !self.runs.iter().any(|run| run.phase.is_active()) {
            return;
        }
        self.ticking = true;
        ctx.spawn(Timer::after(TICK), |me, _, ctx| {
            me.ticking = false;
            me.tick(ctx);
        });
    }

    fn tick(&mut self, ctx: &mut ViewContext<Self>) {
        for index in 0..self.runs.len() {
            let run = &self.runs[index];
            if !run.phase.is_active() {
                continue;
            }
            let Some(terminal) = run.terminal_view(ctx) else {
                continue;
            };
            let view = terminal.as_ref(ctx);
            let command = &run.task.command;
            let progress = command_progress(view, command, run.previous_block.as_ref());
            let interrupted = matches!(progress, CommandProgress::Finished { .. })
                && last_run(view, command).is_some_and(|block| view.was_interrupted(&block));
            let observed = Observed {
                progress,
                interrupted,
                is_free: view.is_free(ctx),
                running_for: run.started.elapsed(),
                stopping_for: run.stopping_since.elapsed(),
            };
            match next_step(&run.phase, run.interruptions, observed) {
                Step::Keep => {}
                Step::Become(phase) => {
                    let run = &mut self.runs[index];
                    if phase == Phase::Running {
                        run.started = Instant::now();
                    }
                    run.phase = phase;
                }
                Step::Interrupt => {
                    self.runs[index].interruptions += 1;
                    interrupt_terminal(&terminal, ctx);
                }
                Step::RunAgain => self.run_in_terminal(index, ctx),
                Step::CloseTerminal => self.close_terminal_of(index, ctx),
            }
        }
        if self.visible {
            ctx.notify();
        }
        self.ensure_ticking(ctx);
    }

    fn close_terminal_of(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let is_shown = self.shown == Some(self.runs[index].id);
        if is_shown {
            self.release_focus(ctx);
        }
        let run = &mut self.runs[index];
        let again = run.phase == Phase::Stopping { again: true };
        if let Some(terminal) = run.terminal.take() {
            close_terminal(&terminal.pane_group, ctx);
        }
        if again {
            self.open_terminal(index, ctx);
        } else {
            run.phase = Phase::Interrupted;
        }
    }

    // ---- Terminals ----------------------------------------------------------------------------

    /// Whether the run that asked for a terminal was not stopped meanwhile.
    pub(crate) fn wants(&self, run_id: u64) -> bool {
        self.runs
            .iter()
            .any(|run| run.id == run_id && run.phase == Phase::Starting && run.terminal.is_none())
    }

    pub(crate) fn attach_terminal(
        &mut self,
        run_id: u64,
        pane_group: ViewHandle<PaneGroup>,
        terminal: &ViewHandle<TerminalView>,
        ctx: &mut ViewContext<Self>,
    ) {
        if let Some(run) = self.runs.iter_mut().find(|run| run.id == run_id) {
            run.terminal = Some(TaskTerminal {
                pane_group,
                view: terminal.downgrade(),
            });
        }
        self.ensure_ticking(ctx);
        ctx.notify();
    }

    pub(crate) fn terminals(&self) -> impl Iterator<Item = &ViewHandle<PaneGroup>> {
        self.runs
            .iter()
            .filter_map(|run| Some(&run.terminal.as_ref()?.pane_group))
    }

    fn run_in(&self, pane_group: EntityId) -> Option<usize> {
        self.runs.iter().position(|run| {
            run.terminal
                .as_ref()
                .is_some_and(|terminal| terminal.pane_group.id() == pane_group)
        })
    }

    pub(crate) fn project_of_terminal(&self, pane_group: EntityId) -> Option<&Path> {
        Some(self.runs[self.run_in(pane_group)?].project.as_path())
    }

    /// Shows the task that runs in `pane_group`, whose project was just selected.
    pub(crate) fn show_terminal(&mut self, pane_group: EntityId, ctx: &mut ViewContext<Self>) {
        self.on_workspace_changed(ctx);
        let Some(index) = self.run_in(pane_group) else {
            return;
        };
        let run = &self.runs[index];
        if Some(&run.project) != self.project.as_ref() {
            return;
        }
        let id = run.id;
        self.show(Some(id), ctx);
        if let Some(terminal) = &self.runs[index].terminal {
            terminal
                .pane_group
                .update(ctx, |pane_group, ctx| pane_group.focus(ctx));
        }
    }

    pub(crate) fn on_terminal_closed(&mut self, pane_group: EntityId, ctx: &mut ViewContext<Self>) {
        let Some(index) = self.run_in(pane_group) else {
            return;
        };
        if self.runs[index].phase.is_active() {
            let again = self.runs[index].phase == Phase::Stopping { again: true };
            self.close_terminal_of(index, ctx);
            if !again {
                self.runs[index].phase = Phase::TerminalClosed;
            }
        } else {
            let phase = self.runs[index].phase.clone();
            self.close_terminal_of(index, ctx);
            self.runs[index].phase = phase;
        }
        ctx.notify();
    }

    fn shown_run(&self) -> Option<&TaskRun> {
        self.project_runs()
            .find(|run| Some(run.id) == self.shown && run.terminal.is_some())
    }

    /// Draws the terminal of a run in the panel. The keyboard stays where it is.
    fn show(&mut self, run: Option<u64>, ctx: &mut ViewContext<Self>) {
        if self.shown != run {
            self.release_focus(ctx);
            self.shown = run;
        }
        ctx.notify();
    }

    /// Called before something in the panel goes away, so that what is typed next doesn't get lost.
    fn release_focus(&self, ctx: &mut ViewContext<Self>) {
        let terminal = self
            .shown_run()
            .and_then(|run| run.terminal.as_ref())
            .map(|terminal| terminal.pane_group.clone());
        let is_focused = ctx.is_self_or_child_focused()
            || terminal.is_some_and(|terminal| terminal.is_self_or_child_focused(ctx));
        if self.visible && is_focused {
            ctx.emit(TasksEvent::FocusReleased);
        }
    }

    // ---- Repeating ----------------------------------------------------------------------------

    /// Watches only the projects where a task repeats.
    fn update_watches(&mut self, ctx: &mut ViewContext<Self>) {
        let wanted: HashSet<PathBuf> = self
            .repeats
            .iter()
            .filter(|repeat| repeat.paused.is_none())
            .map(|repeat| repeat.project.clone())
            .collect();
        self.watches.retain(|project, _| wanted.contains(project));
        for project in wanted {
            if self.watches.contains_key(&project) {
                continue;
            }
            let watcher = ctx.add_model(|ctx| BulkFilesystemWatcher::new(WATCHER_DEBOUNCE, ctx));
            let folder = project.clone();
            ctx.subscribe_to_model(&watcher, move |me, _, event, ctx| {
                me.on_files_changed(&folder, event, ctx)
            });
            let folder = project.clone();
            let filter = Arc::new(move |path: &Path| is_watched(&folder, path));
            let registered = watcher.update(ctx, |watcher, _| {
                watcher.register_path(
                    &project,
                    WatchFilter::with_filter(filter.clone(), filter),
                    RecursiveMode::Recursive,
                )
            });
            let folder = project.clone();
            ctx.spawn(registered, move |me, registered, ctx| {
                if let Err(error) = registered {
                    log::warn!("Failed to watch the files of a project's tasks: {error:#}");
                    me.pause_all(&folder, "não consegui acompanhar os arquivos", ctx);
                }
            });
            self.watches.insert(
                project,
                Watch {
                    _watcher: watcher,
                    saved: Arc::default(),
                    pending: HashSet::new(),
                    changes: 0,
                },
            );
        }
    }

    fn pause_all(&mut self, project: &Path, reason: &str, ctx: &mut ViewContext<Self>) {
        for repeat in &mut self.repeats {
            if repeat.project == project {
                repeat.paused = Some(reason.to_owned());
            }
        }
        self.update_watches(ctx);
        ctx.notify();
    }

    fn on_files_changed(
        &mut self,
        project: &Path,
        event: &BulkFilesystemWatcherEvent,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(watch) = self.watches.get_mut(project) else {
            return;
        };
        watch.pending.extend(
            event
                .added_or_updated_iter()
                .chain(&event.deleted)
                .chain(event.moved.keys())
                .filter(|path| is_watched(project, path))
                .cloned(),
        );
        if watch.pending.is_empty() {
            return;
        }
        watch.changes += 1;
        let changes = watch.changes;
        let project = project.to_path_buf();
        ctx.spawn(Timer::after(QUIET), move |me, _, ctx| {
            let is_quiet = me
                .watches
                .get(&project)
                .is_some_and(|watch| watch.changes == changes);
            if is_quiet {
                me.on_files_saved(project, ctx);
            }
        });
    }

    /// Runs again the tasks whose folder changed, as long as the user agreed to what they run now.
    fn on_files_saved(&mut self, project: PathBuf, ctx: &mut ViewContext<Self>) {
        let Some(watch) = self.watches.get_mut(&project) else {
            return;
        };
        let paths = std::mem::take(&mut watch.pending);
        let saved = watch.saved.clone();
        let files: Vec<TaskFile> = self
            .repeats
            .iter()
            .filter(|repeat| repeat.project == project && repeat.paused.is_none())
            .map(|repeat| repeat.file.clone())
            .collect();
        let folder = project.clone();
        ctx.spawn(
            async move {
                let changed = saved
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .changed(&folder, paths);
                if changed.is_empty() {
                    return (changed, Vec::new());
                }
                let trusted = trusted_tasks(&folder);
                let mut seen = HashSet::new();
                let files: Vec<(TaskFile, TaskTrust)> = files
                    .iter()
                    .filter(|file| seen.insert(file.path.clone()))
                    .filter_map(|file| reread_tasks(&folder, file))
                    .map(|file| {
                        let trust = task_trust(&trusted, &file);
                        (file, trust)
                    })
                    .collect();
                (changed, files)
            },
            move |me, (changed, files), ctx| me.repeat(&project, &changed, &files, ctx),
        );
    }

    fn repeat(
        &mut self,
        project: &Path,
        changed: &[PathBuf],
        files: &[(TaskFile, TaskTrust)],
        ctx: &mut ViewContext<Self>,
    ) {
        let mut ready = Vec::new();
        for repeat in &mut self.repeats {
            if repeat.project != project || !repeat.wants(changed) {
                continue;
            }
            let file = files.iter().find(|(file, _)| file.path == repeat.task.file);
            match file {
                Some((file, trust)) if task_in(file, &repeat.task).is_some() => {
                    if *trust != TaskTrust::Trusted {
                        repeat.paused = Some("os comandos do arquivo mudaram".to_owned());
                    } else if repeat.allow(Instant::now()) {
                        ready.push((repeat.task.clone(), file));
                    }
                }
                Some(_) | None => {
                    repeat.paused = Some("a tarefa saiu do arquivo".to_owned());
                }
            }
        }
        for (task, file) in ready {
            self.start(project, &task, file, ctx);
        }
        self.update_watches(ctx);
        ctx.notify();
    }
}

fn selected_folder(model: &WorkspaceModel) -> Option<PathBuf> {
    let project = model.project(model.selected_project()?)?;
    Some(PathBuf::from(&project.path))
}

impl Entity for TasksPanel {
    type Event = TasksEvent;
}

impl View for TasksPanel {
    fn ui_name() -> &'static str {
        "TasksPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app))
    }
}

impl TypedActionView for TasksPanel {
    type Action = TasksAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            TasksAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceTasks)
            }
            TasksAction::Refresh => {
                self.error = None;
                self.question = None;
                self.refresh(ctx);
            }
            TasksAction::Filter(filter) => self.filter = *filter,
            TasksAction::Run(task) => self.ask(task.clone(), Goal::Run, ctx),
            TasksAction::Stop(task) => self.stop(task, ctx),
            TasksAction::ToggleRepeat(task) => self.toggle_repeat(task, ctx),
            TasksAction::Trust => self.trust(ctx),
            TasksAction::CancelQuestion => self.question = None,
            TasksAction::ShowTerminal(task) => {
                let run = self.run_of(task).map(|run| run.id);
                self.show(run, ctx);
            }
            TasksAction::HideTerminal => self.show(None, ctx),
        }
        ctx.notify();
    }
}
