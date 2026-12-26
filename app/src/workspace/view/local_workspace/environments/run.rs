//! What happens to the services of started environments. No UI here.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use instant::Instant;
use kikito_environments::{
    Environment, Ports, Ready, Service, ServiceKind, compose_services, end_leftover,
    end_portless_leftovers, http_ready, missing_install, port_free, port_open, port_owner,
    suggest_port,
};
use warpui::r#async::Timer;
use warpui::{AppContext, ViewHandle, WeakViewHandle};

use crate::containers::docker::{self, DockerStatus};
use crate::containers::{ContainerSummary, Health, health_from_status};
use crate::local_workspace::model::ProjectId;
use crate::pane_group::PaneGroup;
use crate::terminal::model::RespectObfuscatedSecrets;
use crate::terminal::model::block::BlockId;
use crate::terminal::model::grid::{Dimensions as _, RespectDisplayedOutput};
use crate::terminal::model::index::Point;
use crate::terminal::view::TerminalView;

const INTERRUPTED: &str = "Interrompido no terminal.";
/// Longest piece of a failed command's output shown in the panel.
const MAX_ERROR_CHARS: usize = 220;
/// A service that stayed up this long gets all its restarts back.
const STABLE_AFTER: Duration = Duration::from_secs(60);
const LONGEST_RESTART_DELAY: Duration = Duration::from_secs(30);
/// How long a program that was ended may take to free its port.
const LEFTOVER_RELEASE: Duration = Duration::from_secs(6);

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Phase {
    /// For the services it starts after.
    Waiting,
    /// Looking at the port and at Docker before running.
    Checking,
    Starting,
    Ready,
    /// It fell, and runs again by itself after `at`.
    Restarting {
        attempt: u32,
        at: Instant,
    },
    /// Something started elsewhere from the same folder already answers.
    External {
        program: String,
        pid: u32,
    },
    Busy {
        owner: String,
        suggestion: Option<u16>,
    },
    DockerClosed,
    /// It was running, and someone stopped its container.
    ContainerStopped {
        container: String,
    },
    Failed {
        message: String,
        /// Command that installs the missing packages.
        install: Option<String>,
    },
    /// The user stopped only this service.
    Stopped,
}

impl Phase {
    pub(super) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready | Self::External { .. })
    }

    pub(super) fn needs_attention(&self) -> bool {
        matches!(
            self,
            Self::Busy { .. }
                | Self::DockerClosed
                | Self::ContainerStopped { .. }
                | Self::Failed { .. }
        )
    }

    /// Whether there is something running to stop.
    pub(super) fn can_stop(&self) -> bool {
        matches!(self, Self::Starting | Self::Ready | Self::Restarting { .. })
    }
}

/// The falls of a service that was up.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Restarts {
    pub falls: u32,
    /// Restarts since the service was last stable.
    pub used: u32,
}

impl Restarts {
    /// How long to wait before running the service again, or `None` to leave it stopped. `up_for`
    /// is `None` when it fell before getting ready.
    pub(super) fn after_fall(&mut self, limit: u32, up_for: Option<Duration>) -> Option<Duration> {
        if up_for.is_some() {
            self.falls += 1;
        } else if self.used == 0 {
            return None;
        }
        if up_for.is_some_and(|up_for| up_for >= STABLE_AFTER) {
            self.used = 0;
        }
        if self.used >= limit {
            return None;
        }
        self.used += 1;
        Some(Duration::from_secs(1 << self.used.min(5)).min(LONGEST_RESTART_DELAY))
    }
}

/// Everything the workspace needs to open the terminal of a service.
#[derive(Clone, Debug)]
pub struct ServiceLaunch {
    pub run_id: u64,
    pub folder: PathBuf,
    pub commands: Vec<String>,
    pub variables: BTreeMap<String, String>,
}

/// A service of one or more started environments of the same project.
pub(super) struct ServiceRun {
    /// Tells answers about an earlier attempt from the current one.
    pub id: u64,
    pub project: ProjectId,
    pub service: Service,
    pub phase: Phase,
    pub ports: Ports,
    pub started: Instant,
    /// Failed only because it took too long: it may still get ready.
    pub timed_out: bool,
    pub probing: bool,
    pub install_first: Option<String>,
    pub terminal: Option<ServiceTerminal>,
    pub ready_since: Option<Instant>,
    pub restarts: Restarts,
    /// Last run of the command before the current one, in the same terminal.
    pub previous_block: Option<BlockId>,
    pub read_until: Option<ReadPosition>,
}

/// Lives outside the tabs: only the environment's screen shows it.
pub(super) struct ServiceTerminal {
    pub pane_group: ViewHandle<PaneGroup>,
    pub view: WeakViewHandle<TerminalView>,
}

impl ServiceRun {
    pub(super) fn terminal_view(&self, app: &AppContext) -> Option<ViewHandle<TerminalView>> {
        self.terminal.as_ref()?.view.upgrade(app)
    }

    pub(super) fn get_ready(&mut self) {
        self.phase = Phase::Ready;
        self.timed_out = false;
        self.ready_since = Some(Instant::now());
    }

    /// The command ended with `failure`. What the user interrupts never comes back by itself.
    pub(super) fn fall(&mut self, failure: Phase, interrupted: bool) {
        let up_for = self.ready_since.take().map(|since| since.elapsed());
        let can_help = !interrupted
            && !matches!(
                failure,
                Phase::Failed {
                    install: Some(_),
                    ..
                }
            );
        let delay = can_help
            .then(|| self.restarts.after_fall(self.service.restarts, up_for))
            .flatten();
        self.timed_out = false;
        self.phase = match delay {
            Some(delay) => Phase::Restarting {
                attempt: self.restarts.used,
                at: Instant::now() + delay,
            },
            None if interrupted => Phase::Failed {
                message: INTERRUPTED.to_owned(),
                install: None,
            },
            None => failure,
        };
    }

    pub(super) fn command_line(&self) -> String {
        self.service.command_line(&self.ports)
    }

    /// The command as it is typed in the terminal of the service.
    pub(super) fn typed_command(&self) -> String {
        docker::compose_command(&self.command_line())
    }
}

/// An environment the user started, as it was at that moment.
pub(super) struct ActiveEnvironment {
    pub project: ProjectId,
    pub folder: PathBuf,
    pub environment: Environment,
}

impl ActiveEnvironment {
    pub(super) fn uses(&self, project: ProjectId, service: &Service) -> bool {
        self.project == project
            && self
                .environment
                .services
                .iter()
                .any(|known| known.runs_like(service))
    }
}

/// Whether everything `service` waits for is ready.
pub(super) fn can_start(service: &Service, phase_of: impl Fn(&str) -> Option<Phase>) -> bool {
    service
        .after
        .iter()
        .all(|name| phase_of(name).is_some_and(|phase| phase.is_ready()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Overall {
    Stopped,
    Starting {
        ready: usize,
        total: usize,
    },
    /// Services stopped one by one are not in `total`.
    Running {
        total: usize,
    },
    Attention,
}

impl Overall {
    fn urgency(self) -> u8 {
        match self {
            Self::Stopped => 0,
            Self::Running { .. } => 1,
            Self::Starting { .. } => 2,
            Self::Attention => 3,
        }
    }

    /// The one that most needs to be seen.
    pub(super) fn most_urgent(all: impl Iterator<Item = Self>) -> Option<Self> {
        all.max_by_key(|overall| overall.urgency())
    }
}

pub(super) fn overall(phases: &[Option<Phase>]) -> Overall {
    let total = phases
        .iter()
        .filter(|phase| **phase != Some(Phase::Stopped))
        .count();
    if phases.iter().flatten().any(Phase::needs_attention) {
        return Overall::Attention;
    }
    let ready = phases
        .iter()
        .flatten()
        .filter(|phase| phase.is_ready())
        .count();
    if ready == total {
        Overall::Running { total }
    } else {
        Overall::Starting { ready, total }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::workspace::view::local_workspace) enum CommandProgress {
    NotYet,
    Running,
    Finished { code: i32, error: Option<String> },
}

/// How far the last run of `command` in `terminal` went, looking only after the block `previous`.
pub(in crate::workspace::view::local_workspace) fn command_progress(
    terminal: &TerminalView,
    command: &str,
    previous: Option<&BlockId>,
) -> CommandProgress {
    let model = terminal.model.lock();
    let blocks = model.block_list();
    let Some(block) = blocks
        .blocks()
        .iter()
        .rev()
        .take_while(|block| previous != Some(block.id()))
        .find(|block| !block.is_background() && same_command(&block.command_to_string(), command))
    else {
        return CommandProgress::NotYet;
    };
    if !block.is_done() {
        return CommandProgress::Running;
    }
    let code = block.exit_code().value();
    CommandProgress::Finished {
        code,
        error: (code != 0)
            .then(|| error_line(&block.output_to_string()))
            .flatten(),
    }
}

/// Block of the last run of `command` in `terminal`.
pub(in crate::workspace::view::local_workspace) fn last_run(
    terminal: &TerminalView,
    command: &str,
) -> Option<BlockId> {
    let model = terminal.model.lock();
    model
        .block_list()
        .blocks()
        .iter()
        .rev()
        .find(|block| !block.is_background() && same_command(&block.command_to_string(), command))
        .map(|block| block.id().clone())
}

/// What to type in a terminal that is now in `current` to run `command` in `folder`.
pub(in crate::workspace::view::local_workspace) fn commands_in(
    folder: &Path,
    current: Option<&str>,
    command: String,
) -> Vec<String> {
    let moved = current.is_some_and(|current| !same_folder(Path::new(current), folder));
    moved
        .then(|| format!("cd '{}'", folder.display()))
        .into_iter()
        .chain([command])
        .collect()
}

/// How far the output of a command was read.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ReadPosition {
    block: BlockId,
    columns: usize,
    /// Counts the rows that already left the scrollback.
    next_row: u64,
}

/// Rows of a grid, all counted from the first one ever written.
#[derive(Clone, Copy, Debug)]
struct Rows {
    oldest: u64,
    /// First row after the ones only a scroll can change.
    screen: u64,
    /// First row that may still change.
    end: u64,
}

/// Where to go on reading. `read` is the first row not read yet, if the block was read before.
fn first_unread(read: Option<u64>, is_done: bool, rows: Rows, most: u64) -> u64 {
    let start = match read {
        // The program cleared the screen and writes over it.
        Some(read) if read > rows.end && !is_done => rows.screen,
        Some(read) => read,
        None => rows.oldest,
    };
    start
        .max(rows.oldest)
        .max(rows.end.saturating_sub(most))
        .min(rows.end)
}

/// Whole lines the last run of `command` wrote since `position`, which moves past them.
pub(super) fn new_lines(
    terminal: &TerminalView,
    command: &str,
    position: &mut Option<ReadPosition>,
    most: usize,
) -> Vec<String> {
    let model = terminal.model.lock();
    let Some(block) =
        model.block_list().blocks().iter().rev().find(|block| {
            !block.is_background() && same_command(&block.command_to_string(), command)
        })
    else {
        return Vec::new();
    };
    let output = block.output_grid();
    let grid = output.grid_handler();
    let columns = grid.columns();
    let oldest = grid.num_lines_truncated();
    let is_done = block.is_done();
    let mut end = output.len();
    if !is_done {
        end = end.saturating_sub(1);
        while end > 0 && grid.row_wraps(end - 1) {
            end -= 1;
        }
    }
    let rows = Rows {
        oldest,
        screen: oldest + grid.history_size() as u64,
        end: oldest + end as u64,
    };
    let read = position
        .as_ref()
        .filter(|position| position.block == *block.id())
        .map(|position| {
            if position.columns == columns {
                position.next_row
            } else {
                // Another width renumbers the rows. Losing a second of output beats repeating it.
                rows.end
            }
        });
    let start = first_unread(read, is_done, rows, most as u64);
    *position = Some(ReadPosition {
        block: block.id().clone(),
        columns,
        next_row: rows.end,
    });
    if start >= rows.end || columns == 0 {
        return Vec::new();
    }
    grid.bounds_to_string(
        Point::new((start - oldest) as usize, 0),
        Point::new(end - 1, columns - 1),
        false, /* include_esc_sequences */
        RespectObfuscatedSecrets::Yes,
        false, /* force_obfuscated_secrets */
        RespectDisplayedOutput::No,
    )
    .lines()
    .map(str::to_owned)
    .collect()
}

/// The containers a service left running or stopped, each with the name to tell it by when they
/// are several.
pub(super) fn containers_of<'a>(
    service: &Service,
    folder: &Path,
    command: &str,
    containers: &'a [ContainerSummary],
) -> Vec<(&'a ContainerSummary, Option<String>)> {
    let names = service.containers();
    let compose = compose_services(command);
    let found: Vec<&ContainerSummary> = containers
        .iter()
        .filter(|container| {
            if !names.is_empty() {
                return names.contains(&container.name.as_str());
            }
            let Some(wanted) = &compose else {
                return false;
            };
            let is_wanted = wanted.is_empty()
                || container
                    .compose_service
                    .as_ref()
                    .is_some_and(|service| wanted.contains(service));
            is_wanted
                && container
                    .compose_working_dir
                    .as_deref()
                    .is_some_and(|working_dir| same_folder(Path::new(working_dir), folder))
        })
        .collect();
    let is_alone = found.len() == 1;
    found
        .into_iter()
        .map(|container| {
            let label = container
                .compose_service
                .clone()
                .unwrap_or_else(|| container.name.clone());
            (container, (!is_alone).then_some(label))
        })
        .collect()
}

/// Last `lines` lines of what the last run of `command` wrote, or of whatever ran last in
/// `terminal` when the command is not there yet.
pub(super) fn command_output(terminal: &TerminalView, command: &str, lines: usize) -> String {
    let output = {
        let model = terminal.model.lock();
        let blocks = model.block_list();
        let mut shown = blocks
            .blocks()
            .iter()
            .rev()
            .filter(|block| !block.is_background())
            .peekable();
        let last = shown.peek().copied();
        shown
            .find(|block| same_command(&block.command_to_string(), command))
            .or(last)
            .map(|block| block.output_to_string())
            .unwrap_or_default()
    };
    last_lines(&output, lines)
}

fn last_lines(output: &str, lines: usize) -> String {
    let all: Vec<&str> = output.trim_end().lines().map(str::trim_end).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

fn same_command(typed: &str, command: &str) -> bool {
    typed.split_whitespace().eq(command.split_whitespace())
}

/// The line of the output that best explains the failure.
pub(super) fn error_line(output: &str) -> Option<String> {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| {
            let is_usage_hint = line.starts_with("Usage:") || line.starts_with("Run '");
            !line.is_empty() && !is_usage_hint
        })
        .collect();
    let line = lines
        .iter()
        .rev()
        .take(60)
        .rev()
        .find(|line| {
            let line = line.to_lowercase();
            [
                "error:",
                "error ",
                "erro:",
                "exception",
                "cannot find",
                "eaddrinuse",
            ]
            .iter()
            .any(|mark| line.contains(mark))
        })
        .or(lines.last())?;
    Some(line.chars().take(MAX_ERROR_CHARS).collect())
}

/// What a running or finished command means for its service. `None` keeps the phase and lets the
/// readiness check decide.
pub(super) fn phase_after(
    service: &Service,
    progress: CommandProgress,
    folder: &Path,
) -> Option<Phase> {
    match progress {
        CommandProgress::NotYet => None,
        CommandProgress::Running => (service.runs_as() == ServiceKind::Command
            && service.ready == Ready::Opened)
            .then_some(Phase::Ready),
        CommandProgress::Finished { code: 0, .. } => match service.runs_as() {
            ServiceKind::Preparation => Some(Phase::Ready),
            ServiceKind::Container => {
                matches!(service.ready, Ready::Finished | Ready::Opened).then_some(Phase::Ready)
            }
            // A script may leave what it starts running and end.
            ServiceKind::Command if service.ready == Ready::Opened => Some(Phase::Ready),
            ServiceKind::Command => Some(Phase::Failed {
                message: "O comando terminou sozinho.".to_owned(),
                install: None,
            }),
        },
        CommandProgress::Finished { code, error } => Some(Phase::Failed {
            message: match (code, error) {
                (130, _) => INTERRUPTED.to_owned(),
                (_, Some(error)) => error,
                (code, None) => format!("Parou com o código {code}."),
            },
            install: missing_install(folder),
        }),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Step {
    Keep,
    Become(Phase),
    TimeOut,
    Probe,
}

/// What to do with a service that has a terminal, given how far its command went.
pub(super) fn next_step(
    service: &Service,
    phase: &Phase,
    timed_out: bool,
    waited: Duration,
    progress: CommandProgress,
    folder: &Path,
) -> Step {
    let failed = matches!(phase, Phase::Failed { .. });
    // The user may run a failed command again in its terminal.
    if failed && !timed_out && progress != CommandProgress::Running {
        return Step::Keep;
    }
    match phase_after(service, progress, folder) {
        Some(next) if next == *phase => Step::Keep,
        Some(next) => Step::Become(next),
        None if *phase == Phase::Ready => Step::Keep,
        None if !failed && waited > Duration::from_secs(service.timeout_seconds) => Step::TimeOut,
        None => Step::Probe,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Preflight {
    Go,
    Stop(Phase),
}

/// Looks at the folder, Docker and the port before running the service.
pub(super) async fn preflight(
    service: Service,
    folder: PathBuf,
    ports: Ports,
    known_owners: Vec<(u16, String)>,
    patience: Duration,
) -> Preflight {
    if !folder.is_dir() {
        return Preflight::Stop(Phase::Failed {
            message: format!("A pasta {} não existe.", folder.display()),
            install: None,
        });
    }
    let port = ports.get(&service.name).copied();
    let kind = service.runs_as();
    if kind == ServiceKind::Container {
        match docker::probe().await {
            DockerStatus::Running => docker::detect_compose().await,
            DockerStatus::NotInstalled => {
                return Preflight::Stop(Phase::Failed {
                    message: "O Docker não está instalado neste computador.".to_owned(),
                    install: None,
                });
            }
            DockerStatus::Checking | DockerStatus::Stopped => {
                return Preflight::Stop(Phase::DockerClosed);
            }
        }
    }
    if kind == ServiceKind::Command
        && port.is_none()
        && let Err(error) = end_portless_leftovers(&service.name, &folder)
    {
        return Preflight::Stop(Phase::Failed {
            message: format!("O serviço ainda roda de antes. {error:#}"),
            install: None,
        });
    }
    let asked = Instant::now();
    while port.is_some_and(|port| !port_free(port)) && asked.elapsed() < patience {
        Timer::after(Duration::from_millis(300)).await;
    }
    let Some(port) = port.filter(|port| !port_free(*port)) else {
        return Preflight::Go;
    };
    let busy = |owner: String| {
        let taken = ports.values().copied().collect();
        Preflight::Stop(Phase::Busy {
            owner,
            suggestion: service
                .uses_own_port()
                .then(|| suggest_port(port, &taken))
                .flatten(),
        })
    };
    if let Some((_, owner)) = known_owners.into_iter().find(|(known, _)| *known == port) {
        return busy(owner);
    }
    let holder = docker::list().await.ok().and_then(|containers| {
        containers.into_iter().find(|container| {
            container.state.is_active()
                && container
                    .ports
                    .iter()
                    .any(|published| published.host_port == port.to_string())
        })
    });
    if let Some(container) = holder {
        let same_folder = container
            .compose_working_dir
            .as_deref()
            .is_some_and(|working_dir| same_folder(Path::new(working_dir), &folder));
        let is_its_own = service.containers().contains(&container.name.as_str());
        // `docker start` and `docker compose up` leave a container that already runs as it is.
        return if is_its_own || (kind == ServiceKind::Container && same_folder) {
            Preflight::Go
        } else {
            busy(format!("o container {}", container.name))
        };
    }
    let owner = port_owner(port);
    if kind == ServiceKind::Command
        && let Some(owner) = &owner
        && end_leftover(owner.pid, &service.name, &folder)
    {
        let ended = Instant::now();
        while !port_free(port) && ended.elapsed() < LEFTOVER_RELEASE {
            Timer::after(Duration::from_millis(300)).await;
        }
        if port_free(port) {
            return Preflight::Go;
        }
    }
    match owner {
        Some(owner)
            if kind == ServiceKind::Command
                && owner
                    .folder
                    .as_deref()
                    .is_some_and(|owner| same_folder(owner, &folder)) =>
        {
            Preflight::Stop(Phase::External {
                program: owner.program,
                pid: owner.pid,
            })
        }
        Some(owner) => busy(match owner.folder.as_deref().and_then(Path::file_name) {
            Some(name) => format!("{} (pasta {})", owner.program, name.to_string_lossy()),
            None => owner.program,
        }),
        None => busy("outro programa".to_owned()),
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        (Ok(_) | Err(_), _) => false,
    }
}

/// What the containers of a service that was up say about it now. `None` keeps the phase.
pub(super) fn phase_from_containers(
    service: &Service,
    phase: &Phase,
    running: &HashSet<String>,
) -> Option<Phase> {
    let stopped = service
        .containers()
        .into_iter()
        .find(|name| !running.contains(*name));
    match (phase, stopped) {
        (Phase::Ready, Some(container)) => Some(Phase::ContainerStopped {
            container: container.to_owned(),
        }),
        (Phase::ContainerStopped { .. }, None) => Some(Phase::Ready),
        (
            Phase::Waiting
            | Phase::Checking
            | Phase::Starting
            | Phase::Ready
            | Phase::Restarting { .. }
            | Phase::External { .. }
            | Phase::Busy { .. }
            | Phase::DockerClosed
            | Phase::ContainerStopped { .. }
            | Phase::Failed { .. }
            | Phase::Stopped,
            _,
        ) => None,
    }
}

/// Whether the service answers the way its definition expects.
pub(super) async fn probe(service: Service, ports: Ports) -> bool {
    let port = ports.get(&service.name).copied();
    match &service.ready {
        Ready::Port => port.is_some_and(port_open),
        Ready::Address(_) => service
            .address(&ports)
            .is_some_and(|address| http_ready(&address)),
        Ready::Healthy => {
            let Some(port) = port.map(|port| port.to_string()) else {
                return false;
            };
            docker::list().await.is_ok_and(|containers| {
                containers.iter().any(|container| {
                    container.state.is_active()
                        && container
                            .ports
                            .iter()
                            .any(|published| published.host_port == port)
                        && match health_from_status(&container.status) {
                            Some(Health::Healthy) | None => true,
                            Some(Health::Starting | Health::Unhealthy) => false,
                        }
                })
            })
        }
        Ready::Finished | Ready::Opened => false,
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
