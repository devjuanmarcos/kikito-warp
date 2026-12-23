//! What happens to the services of started environments. No UI here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use instant::Instant;
use kikito_environments::{
    Environment, Ports, Ready, Service, ServiceKind, http_ready, missing_install, port_free,
    port_open, port_owner, suggest_port,
};
use warpui::r#async::Timer;

use crate::containers::docker::{self, DockerStatus};
use crate::containers::{Health, health_from_status};
use crate::local_workspace::model::ProjectId;
use crate::terminal::view::TerminalView;

/// Longest piece of a failed command's output shown in the panel.
const MAX_ERROR_CHARS: usize = 220;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Phase {
    /// For the services it starts after.
    Waiting,
    /// Looking at the port and at Docker before running.
    Checking,
    Starting,
    Ready,
    /// Something started elsewhere from the same folder already answers.
    External,
    Busy {
        owner: String,
        suggestion: Option<u16>,
    },
    DockerClosed,
    Failed {
        message: String,
        /// Command that installs the missing packages.
        install: Option<String>,
    },
}

impl Phase {
    pub(super) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready | Self::External)
    }

    pub(super) fn needs_attention(&self) -> bool {
        matches!(
            self,
            Self::Busy { .. } | Self::DockerClosed | Self::Failed { .. }
        )
    }
}

/// Everything the workspace needs to open the terminal of a service.
#[derive(Clone, Debug)]
pub struct ServiceLaunch {
    pub run_id: u64,
    pub project: ProjectId,
    pub environment: String,
    pub service: String,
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
    pub probing: bool,
    pub install_first: Option<String>,
    pub tab: Option<ServiceTab>,
}

pub(super) struct ServiceTab {
    pub workspace_tab_id: String,
    pub terminal: warpui::WeakViewHandle<TerminalView>,
}

impl ServiceRun {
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
    Starting { ready: usize, total: usize },
    Running { total: usize },
    Attention,
}

pub(super) fn overall(phases: &[Option<Phase>]) -> Overall {
    let total = phases.len();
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
pub(super) enum CommandProgress {
    NotYet,
    Running,
    Finished { code: i32, error: Option<String> },
}

/// How far the last run of `command` in `terminal` went.
pub(super) fn command_progress(terminal: &TerminalView, command: &str) -> CommandProgress {
    let same = |typed: &str| typed.split_whitespace().eq(command.split_whitespace());
    let model = terminal.model.lock();
    let blocks = model.block_list();
    let Some(block) = blocks
        .blocks()
        .iter()
        .rev()
        .find(|block| !block.is_background() && same(&block.command_to_string()))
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
        CommandProgress::Running => (service.kind == ServiceKind::Command
            && service.ready == Ready::Opened)
            .then_some(Phase::Ready),
        CommandProgress::Finished { code: 0, .. } => match service.kind {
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
                (130, _) => "Interrompido no terminal.".to_owned(),
                (_, Some(error)) => error,
                (code, None) => format!("Parou com o código {code}."),
            },
            install: missing_install(folder),
        }),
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
    if service.kind == ServiceKind::Container {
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
        // `docker compose up` leaves a container that already runs as it is.
        return if service.kind == ServiceKind::Container && same_folder {
            Preflight::Go
        } else {
            busy(format!("o container {}", container.name))
        };
    }
    match port_owner(port) {
        Some(owner)
            if service.kind == ServiceKind::Command
                && owner
                    .folder
                    .as_deref()
                    .is_some_and(|owner| same_folder(owner, &folder)) =>
        {
            Preflight::Stop(Phase::External)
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
