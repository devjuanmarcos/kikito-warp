//! What the panel shows in the place of the project's content, and the terminals it holds.

use std::collections::HashMap;
use std::time::Duration;

use chrono::Local;
use instant::Instant;
use kikito_environments::{Service, ServiceKind, compose_stop_arguments};
use pathfinder_color::ColorU;
use warpui::r#async::Timer;
use warpui::{AppContext, EntityId, ViewContext, ViewHandle};

use super::run::{CommandProgress, Overall, Phase, ServiceRun, ServiceTerminal, command_progress};
use super::{EnvironmentKey, EnvironmentsEvent, EnvironmentsPanel, log_of, render};
use crate::local_workspace::model::ProjectId;
use crate::pane_group::PaneGroup;
use crate::terminal::view::TerminalView;

/// Lets the program end on its own before its terminal goes away.
const GRACE: Duration = Duration::from_millis(1200);
/// Ctrl+C sent to a service that goes on after the first, like a batch file asking to confirm.
const MORE_INTERRUPTIONS: u8 = 2;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Screen {
    Workbench {
        /// Environment whose services were on screen before.
        from: Option<EnvironmentKey>,
    },
    Environment {
        key: EnvironmentKey,
        showing: Showing,
    },
}

/// The part of an environment beside its list of services.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Showing {
    Service(String),
    Logs,
}

/// The service to look at first: the one with a problem, or else the first of `services`.
pub(super) fn first_to_show<'a>(
    services: impl Iterator<Item = (&'a str, Option<Phase>)>,
) -> Option<&'a str> {
    let mut first = None;
    for (name, phase) in services {
        if phase.is_some_and(|phase| phase.needs_attention()) {
            return Some(name);
        }
        first = first.or(Some(name));
    }
    first
}

impl EnvironmentsPanel {
    /// Whether the panel takes the place of the project's content instead of sitting beside it.
    pub(crate) fn has_screen(&self) -> bool {
        self.visible && self.screen.is_some()
    }

    pub(super) fn set_screen(&mut self, screen: Option<Screen>, ctx: &mut ViewContext<Self>) {
        let shows_logs = matches!(
            &screen,
            Some(Screen::Environment {
                showing: Showing::Logs,
                ..
            })
        );
        if !shows_logs {
            self.close_logs();
        }
        if self.screen == screen {
            return;
        }
        self.menu = None;
        self.port_edit = None;
        ctx.emit(if screen.is_some() {
            EnvironmentsEvent::ScreenOpened
        } else {
            EnvironmentsEvent::ScreenClosed
        });
        self.screen = screen;
        ctx.notify();
    }

    pub(crate) fn hide_screen(&mut self, ctx: &mut ViewContext<Self>) {
        self.set_screen(None, ctx);
    }

    /// `saved` is the environment as the workbench left it.
    pub(super) fn leave_workbench(
        &mut self,
        saved: Option<&EnvironmentKey>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.workbench = None;
        let from = match self.screen.take() {
            Some(Screen::Workbench { from }) => from,
            Some(Screen::Environment { .. }) | None => None,
        };
        let back_to = from.map(|from| saved.cloned().unwrap_or(from));
        if let Some(key) = &back_to {
            self.reload(key.place, ctx);
            self.open_environment(key, ctx);
        }
        // It may have been deleted there.
        if self.screen.is_none() {
            ctx.emit(EnvironmentsEvent::ScreenClosed);
            ctx.notify();
        }
    }

    // ---- One environment ----------------------------------------------------------------------

    pub(super) fn open_environment(&mut self, key: &EnvironmentKey, ctx: &mut ViewContext<Self>) {
        let Some(environment) = self.environment(key) else {
            return;
        };
        let order: Vec<&Service> = environment
            .start_order()
            .unwrap_or_else(|_| environment.services.iter().collect());
        let first = first_to_show(
            order
                .into_iter()
                .map(|service| (service.name.as_str(), self.phase_of(key, service))),
        );
        let showing = first.map_or(Showing::Logs, |name| Showing::Service(name.to_owned()));
        self.show(key, showing, ctx);
    }

    pub(super) fn show(
        &mut self,
        key: &EnvironmentKey,
        showing: Showing,
        ctx: &mut ViewContext<Self>,
    ) {
        let shows_logs = showing == Showing::Logs;
        self.set_screen(
            Some(Screen::Environment {
                key: key.clone(),
                showing,
            }),
            ctx,
        );
        let has_logs = self
            .logs_view
            .as_ref()
            .is_some_and(|logs| logs.as_ref(ctx).key == *key);
        if shows_logs && !has_logs {
            self.open_logs(key, ctx);
        }
        self.focus_screen(ctx);
        ctx.notify();
    }

    /// Whether the terminal of this run is, or is about to be, on screen.
    pub(crate) fn shows_run(&self, run_id: u64) -> bool {
        self.visible && self.run_on_screen().is_some_and(|run| run.id == run_id)
    }

    fn run_on_screen(&self) -> Option<&ServiceRun> {
        match self.screen.as_ref()? {
            Screen::Environment {
                key,
                showing: Showing::Service(name),
            } => {
                let service = self.active(key)?.environment.service(name)?;
                self.run_of(key.place, service)
            }
            Screen::Environment {
                showing: Showing::Logs,
                ..
            }
            | Screen::Workbench { .. } => None,
        }
    }

    /// Gives the keyboard to the terminal on screen. With none, the panel takes it, so that what is
    /// typed doesn't reach a tab that is hidden behind the screen.
    pub(crate) fn focus_screen(&self, ctx: &mut ViewContext<Self>) {
        let pane_group = self
            .run_on_screen()
            .and_then(|run| run.terminal.as_ref())
            .map(|terminal| terminal.pane_group.clone());
        match pane_group {
            Some(pane_group) => pane_group.update(ctx, |pane_group, ctx| pane_group.focus(ctx)),
            None => ctx.focus_self(),
        }
    }

    // ---- Terminals ----------------------------------------------------------------------------

    pub(crate) fn attach_terminal(
        &mut self,
        run_id: u64,
        pane_group: ViewHandle<PaneGroup>,
        terminal: &ViewHandle<TerminalView>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(run) = self.runs.iter_mut().find(|run| run.id == run_id) else {
            return;
        };
        run.terminal = Some(ServiceTerminal {
            pane_group,
            view: terminal.downgrade(),
        });
        if self.shows_run(run_id) {
            self.focus_screen(ctx);
        }
        ctx.notify();
    }

    pub(crate) fn terminals(&self) -> impl Iterator<Item = &ViewHandle<PaneGroup>> {
        self.runs
            .iter()
            .filter_map(|run| Some(&run.terminal.as_ref()?.pane_group))
    }

    pub(crate) fn project_of_terminal(&self, pane_group: EntityId) -> Option<ProjectId> {
        self.run_in(pane_group).map(|run| run.place.project)
    }

    fn run_in(&self, pane_group: EntityId) -> Option<&ServiceRun> {
        self.runs.iter().find(|run| {
            run.terminal
                .as_ref()
                .is_some_and(|terminal| terminal.pane_group.id() == pane_group)
        })
    }

    /// Shows the service that runs in `pane_group`, whose project was just selected.
    pub(crate) fn show_terminal(&mut self, pane_group: EntityId, ctx: &mut ViewContext<Self>) {
        self.on_workspace_changed(ctx);
        let Some(run) = self.run_in(pane_group) else {
            return;
        };
        let found = self
            .active
            .iter()
            .filter(|active| active.place == run.place)
            .find_map(|active| {
                let service = active
                    .environment
                    .services
                    .iter()
                    .find(|service| service.runs_like(&run.service))?;
                let key = EnvironmentKey {
                    place: active.place,
                    name: active.environment.name.clone(),
                };
                Some((key, Showing::Service(service.name.clone())))
            });
        if let Some((key, showing)) = found {
            self.show(&key, showing, ctx);
        }
    }

    pub(crate) fn on_terminal_closed(&mut self, pane_group: EntityId, ctx: &mut ViewContext<Self>) {
        let Some(run) = self.runs.iter_mut().find(|run| {
            run.terminal
                .as_ref()
                .is_some_and(|terminal| terminal.pane_group.id() == pane_group)
        }) else {
            return;
        };
        if let Some(terminal) = run.terminal.take() {
            close(&terminal.pane_group, ctx);
        }
        match run.service.runs_as() {
            // The container goes on without the terminal that started it.
            ServiceKind::Container
                if matches!(run.phase, Phase::Ready | Phase::ContainerStopped { .. }) => {}
            ServiceKind::Container | ServiceKind::Command | ServiceKind::Preparation
                if run.phase == Phase::Stopped => {}
            ServiceKind::Container | ServiceKind::Command | ServiceKind::Preparation => {
                run.phase = Phase::Failed {
                    message: "O terminal foi fechado.".to_owned(),
                    install: None,
                };
            }
        }
        if self.has_screen() {
            self.focus_screen(ctx);
        }
        self.refresh_signals(ctx);
        ctx.notify();
    }

    /// Stops one service and leaves the rest of the environment as it is. Its terminal stays, with
    /// what it wrote.
    pub(super) fn stop_service(
        &mut self,
        key: &EnvironmentKey,
        name: &str,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(active) = self.active(key) else {
            return;
        };
        let folder = active.folder.clone();
        let Some(service) = active.environment.service(name) else {
            return;
        };
        let Some(index) = self.runs.iter().position(|run| {
            run.place == key.place && run.service.runs_like(service) && run.phase.can_stop()
        }) else {
            return;
        };
        let run = &self.runs[index];
        let containers: Vec<String> = run
            .service
            .containers()
            .into_iter()
            .map(str::to_owned)
            .collect();
        if !containers.is_empty() {
            self.stop_containers(name.to_owned(), containers, ctx);
        } else if run.service.runs_as() == ServiceKind::Container {
            let Some(arguments) = compose_stop_arguments(&run.command_line()) else {
                self.notice = Some(format!(
                    "{name} continua rodando: pare no painel Containers."
                ));
                ctx.notify();
                return;
            };
            self.run_compose_stop(index, arguments, &folder, ctx);
        }
        self.last_closed = Some(Instant::now());
        let run = &mut self.runs[index];
        run.phase = Phase::Stopped;
        run.ready_since = None;
        let id = run.id;
        log_of(&mut self.logs, run.place, &run.service).note(
            Local::now(),
            &render::phase_label(&run.service, &Phase::Stopped),
        );
        self.interrupt_service(id, MORE_INTERRUPTIONS, ctx);
        self.refresh_signals(ctx);
        ctx.notify();
    }

    fn interrupt_service(&mut self, run_id: u64, more: u8, ctx: &mut ViewContext<Self>) {
        let Some(run) = self
            .runs
            .iter_mut()
            .find(|run| run.id == run_id && run.phase == Phase::Stopped)
        else {
            return;
        };
        let Some(terminal) = run.terminal_view(ctx) else {
            return;
        };
        let progress = command_progress(
            terminal.as_ref(ctx),
            &run.typed_command(),
            run.previous_block.as_ref(),
        );
        match progress {
            CommandProgress::Finished { .. } => {}
            CommandProgress::Running if more > 0 => {
                interrupt(&terminal, ctx);
                ctx.spawn(Timer::after(GRACE), move |me, _, ctx| {
                    me.interrupt_service(run_id, more - 1, ctx)
                });
            }
            // It ignores Ctrl+C, or would still run after what is before it in the queue.
            CommandProgress::Running | CommandProgress::NotYet => {
                if let Some(terminal) = run.terminal.take() {
                    end_terminal(terminal, ctx);
                }
                ctx.notify();
            }
        }
    }

    // ---- Signals ------------------------------------------------------------------------------

    /// Color for the project's started environments, or `None` when nothing runs.
    pub(crate) fn signal_of(&self, project: ProjectId) -> Option<ColorU> {
        self.signals.get(&project).copied()
    }

    pub(super) fn refresh_signals(&mut self, ctx: &mut ViewContext<Self>) {
        let mut signals = HashMap::new();
        for active in &self.active {
            let overall = Overall::most_urgent(
                self.active
                    .iter()
                    .filter(|other| other.place.project == active.place.project)
                    .map(|other| {
                        self.overall(&EnvironmentKey {
                            place: other.place,
                            name: other.environment.name.clone(),
                        })
                    }),
            );
            if let Some(overall) = overall
                && overall != (Overall::Running { total: 0 })
            {
                signals.insert(active.place.project, render::overall_dot(overall));
            }
        }
        if self.signals != signals {
            self.signals = signals;
            ctx.emit(EnvironmentsEvent::SignalsChanged);
        }
    }
}

pub(in crate::workspace::view::local_workspace) fn interrupt(
    terminal: &ViewHandle<TerminalView>,
    ctx: &mut AppContext,
) {
    terminal.update(ctx, |terminal, ctx| {
        let is_running = terminal
            .model
            .lock()
            .block_list()
            .active_block()
            .is_active_and_long_running();
        if is_running {
            terminal.user_write_ctrl_c_to_pty(ctx);
        }
    });
}

/// Ends what runs in `terminal`, which goes away right after.
pub(super) fn end_terminal(terminal: ServiceTerminal, ctx: &mut ViewContext<EnvironmentsPanel>) {
    for view in terminal.pane_group.as_ref(ctx).terminal_views(ctx) {
        interrupt(&view, ctx);
    }
    ctx.spawn(Timer::after(GRACE), move |_, _, ctx| {
        close(&terminal.pane_group, ctx)
    });
}

pub(in crate::workspace::view::local_workspace) fn close(
    pane_group: &ViewHandle<PaneGroup>,
    ctx: &mut AppContext,
) {
    pane_group.update(ctx, |pane_group, ctx| {
        pane_group.for_all_terminal_panes(
            |terminal, ctx| {
                let is_running = terminal
                    .model
                    .lock()
                    .block_list()
                    .active_block()
                    .is_active_and_long_running();
                if is_running {
                    terminal.shutdown_pty(ctx);
                }
            },
            ctx,
        );
        pane_group.clean_up_panes(ctx);
    });
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
