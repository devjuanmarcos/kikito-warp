//! What happens to the tasks that were started, and when they run again. No UI here.

use std::path::PathBuf;
use std::time::Duration;

use instant::Instant;
use kikito_environments::{Task, TaskFile};
use warpui::{AppContext, ViewHandle, WeakViewHandle};

use super::super::environments::CommandProgress;
use super::TaskId;
use crate::pane_group::PaneGroup;
use crate::terminal::model::block::BlockId;
use crate::terminal::view::TerminalView;

/// Time between two Ctrl+C, for a program that ends on its own or a batch file that asks first.
pub(super) const GRACE: Duration = Duration::from_millis(1200);
const MOST_INTERRUPTIONS: u8 = 3;
/// How long an interrupted terminal has to be ready for the next command.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(10);
/// A task that repeats this often in a minute is changing the files that make it repeat.
const MOST_REPEATS: usize = 12;
const REPEATS_WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Phase {
    Starting,
    Running,
    /// Waiting for the command to end, to run it once more when `again`.
    Stopping {
        again: bool,
    },
    Passed {
        took: Duration,
    },
    Failed {
        took: Duration,
        error: Option<String>,
    },
    Interrupted,
    TerminalClosed,
}

impl Phase {
    pub(super) fn is_active(&self) -> bool {
        matches!(self, Self::Starting | Self::Running | Self::Stopping { .. })
    }
}

/// Everything the workspace needs to open the terminal of a task.
#[derive(Clone, Debug)]
pub struct TaskLaunch {
    pub run_id: u64,
    pub folder: PathBuf,
    pub command: String,
}

/// Lives outside the tabs: only the tasks panel shows it.
pub(super) struct TaskTerminal {
    pub pane_group: ViewHandle<PaneGroup>,
    pub view: WeakViewHandle<TerminalView>,
}

/// The last run of a task, with the terminal it uses.
pub(super) struct TaskRun {
    pub id: u64,
    pub project: PathBuf,
    pub task: TaskId,
    pub name: String,
    pub folder: PathBuf,
    pub phase: Phase,
    pub started: Instant,
    /// When the current stop was asked for.
    pub stopping_since: Instant,
    pub interruptions: u8,
    /// Last run of the command before the current one, in the same terminal.
    pub previous_block: Option<BlockId>,
    pub terminal: Option<TaskTerminal>,
}

impl TaskRun {
    pub(super) fn terminal_view(&self, app: &AppContext) -> Option<ViewHandle<TerminalView>> {
        self.terminal.as_ref()?.view.upgrade(app)
    }

    pub(super) fn stop(&mut self, again: bool) {
        if !matches!(self.phase, Phase::Stopping { .. }) {
            self.stopping_since = Instant::now();
            self.interruptions = 0;
        }
        self.phase = Phase::Stopping { again };
    }
}

/// What a look at the terminal of a run found.
pub(super) struct Observed {
    pub progress: CommandProgress,
    /// The user pressed Ctrl+C in it.
    pub interrupted: bool,
    /// Ready for another command.
    pub is_free: bool,
    pub running_for: Duration,
    pub stopping_for: Duration,
}

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Keep,
    Become(Phase),
    /// Ctrl+C.
    Interrupt,
    /// It ignores Ctrl+C, or would still run after what is before it in the queue.
    CloseTerminal,
    RunAgain,
}

pub(super) fn next_step(phase: &Phase, interruptions: u8, observed: Observed) -> Step {
    let Observed {
        progress,
        interrupted,
        is_free,
        running_for,
        stopping_for,
    } = observed;
    let ended = |code: i32, error: Option<String>| {
        if code == 0 {
            Phase::Passed { took: running_for }
        } else if interrupted || code == 130 {
            Phase::Interrupted
        } else {
            Phase::Failed {
                took: running_for,
                error,
            }
        }
    };
    match (phase, progress) {
        (Phase::Starting, CommandProgress::NotYet) => Step::Keep,
        (Phase::Starting, CommandProgress::Running) => Step::Become(Phase::Running),
        (Phase::Running, CommandProgress::Running) => Step::Keep,
        // The terminal was cleared right after the command ended.
        (Phase::Running, CommandProgress::NotYet) if is_free => Step::Become(Phase::Interrupted),
        (Phase::Running, CommandProgress::NotYet) => Step::Keep,
        (Phase::Starting | Phase::Running, CommandProgress::Finished { code, error }) => {
            Step::Become(ended(code, error))
        }
        (Phase::Stopping { again: true }, CommandProgress::Finished { .. }) => {
            if is_free {
                Step::RunAgain
            } else if stopping_for > PROMPT_TIMEOUT {
                Step::CloseTerminal
            } else {
                Step::Keep
            }
        }
        (Phase::Stopping { again: false }, CommandProgress::Finished { code: 0, .. }) => {
            Step::Become(Phase::Passed { took: running_for })
        }
        (Phase::Stopping { again: false }, CommandProgress::Finished { .. }) => {
            Step::Become(Phase::Interrupted)
        }
        (Phase::Stopping { .. }, CommandProgress::Running) => {
            if stopping_for < GRACE * u32::from(interruptions) {
                Step::Keep
            } else if interruptions < MOST_INTERRUPTIONS {
                Step::Interrupt
            } else {
                Step::CloseTerminal
            }
        }
        (Phase::Stopping { .. }, CommandProgress::NotYet) => Step::CloseTerminal,
        (
            Phase::Passed { .. }
            | Phase::Failed { .. }
            | Phase::Interrupted
            | Phase::TerminalClosed,
            _,
        ) => Step::Keep,
    }
}

/// A task that runs again when a file of its folder is saved.
pub(super) struct Repeat {
    pub project: PathBuf,
    pub task: TaskId,
    /// The file as it was when the user turned this on.
    pub file: TaskFile,
    /// Why it stopped repeating.
    pub paused: Option<String>,
    recent: Vec<Instant>,
}

impl Repeat {
    pub(super) fn new(project: PathBuf, task: TaskId, file: TaskFile) -> Self {
        Self {
            project,
            task,
            file,
            paused: None,
            recent: Vec::new(),
        }
    }

    pub(super) fn wants(&self, changed: &[PathBuf]) -> bool {
        self.paused.is_none()
            && changed
                .iter()
                .any(|path| path.starts_with(&self.file.folder))
    }

    /// Whether it may run once more at `now`. Pauses when it repeats without end.
    pub(super) fn allow(&mut self, now: Instant) -> bool {
        self.recent
            .retain(|time| now.duration_since(*time) < REPEATS_WINDOW);
        if self.recent.len() >= MOST_REPEATS {
            self.paused = Some("a tarefa muda os arquivos que a fazem repetir".to_owned());
            self.recent.clear();
            return false;
        }
        self.recent.push(now);
        true
    }
}

pub(super) fn task_in<'a>(file: &'a TaskFile, id: &TaskId) -> Option<&'a Task> {
    (file.path == id.file)
        .then(|| file.tasks.iter().find(|task| task.command == id.command))
        .flatten()
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
