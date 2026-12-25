//! Defers starting a local shell until its terminal is first painted.
//!
//! Restored sessions in hidden tabs or projects, unassigned tabs and the local workspace's
//! stand-in tab are never shown until the user navigates to them, so spawning and bootstrapping
//! their shells up front only competes with the visible terminals for CPU.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use instant::Instant;
use warpui::r#async::Timer;
use warpui::{AppContext, Entity, EntityId, ModelContext, SingletonEntity, WindowId};

/// How long a startup waits for its window to present a first frame before the shell starts
/// anyway, so a window that never builds a scene can't strand its shells. GUI windows paint
/// within milliseconds of being created or restored.
const FIRST_FRAME_GRACE_PERIOD: Duration = Duration::from_secs(2);

/// How often queued startups are re-evaluated while any are waiting.
const QUEUE_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Starts the shell.
pub type StartShell = Box<dyn FnOnce(&mut AppContext)>;

/// Window currently hosting the terminal that owns a queued startup, which changes when its tab is
/// dragged to another window. `None` once the terminal no longer exists.
pub type FindStartupWindow = Box<dyn Fn(&AppContext) -> Option<WindowId>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupDecision {
    Start,
    Wait,
}

fn startup_decision(
    starts_hidden: bool,
    window_has_frame: bool,
    view_painted: bool,
    time_queued: Duration,
) -> StartupDecision {
    let should_start = if starts_hidden {
        true
    } else if window_has_frame {
        view_painted
    } else {
        time_queued >= FIRST_FRAME_GRACE_PERIOD
    };
    if should_start {
        StartupDecision::Start
    } else {
        StartupDecision::Wait
    }
}

struct QueuedStartup {
    terminal_view_id: EntityId,
    queued_at: Instant,
    find_window: FindStartupWindow,
    start: StartShell,
}

#[derive(Default)]
pub struct ShellStartupQueue {
    queued: VecDeque<QueuedStartup>,
    /// Terminals whose shell starts even if they are never shown.
    start_hidden: HashSet<EntityId>,
    is_pump_scheduled: bool,
}

impl ShellStartupQueue {
    /// Starts the shell of `terminal_view_id` without waiting for it to be painted, for terminals
    /// opened in the background to run a command. Works before or after the startup is queued.
    pub fn start_while_hidden(&mut self, terminal_view_id: EntityId) {
        self.start_hidden.insert(terminal_view_id);
    }

    /// Queues a shell startup until `terminal_view_id` is painted in its window.
    pub fn enqueue(
        &mut self,
        terminal_view_id: EntityId,
        find_window: FindStartupWindow,
        start: StartShell,
        ctx: &mut ModelContext<Self>,
    ) {
        self.queued.push_back(QueuedStartup {
            terminal_view_id,
            queued_at: Instant::now(),
            find_window,
            start,
        });
        self.schedule_pump(Duration::ZERO, ctx);
    }

    /// Starts are always run from a spawned callback rather than synchronously from
    /// [`Self::enqueue`], whose caller is in the middle of updating the terminal manager that the
    /// start would update again.
    fn schedule_pump(&mut self, delay: Duration, ctx: &mut ModelContext<Self>) {
        if self.is_pump_scheduled {
            return;
        }
        self.is_pump_scheduled = true;
        let _ = ctx.spawn(
            async move {
                if !delay.is_zero() {
                    Timer::after(delay).await;
                }
            },
            |queue, _, ctx| {
                queue.is_pump_scheduled = false;
                queue.pump(ctx);
            },
        );
    }

    fn pump(&mut self, ctx: &mut ModelContext<Self>) {
        let now = Instant::now();
        let mut ready = Vec::new();
        let mut remaining = VecDeque::with_capacity(self.queued.len());
        for startup in std::mem::take(&mut self.queued) {
            // Drops the startup's resources when its pane was closed before it was ever shown.
            let Some(window_id) = (startup.find_window)(ctx) else {
                self.start_hidden.remove(&startup.terminal_view_id);
                continue;
            };
            let decision = startup_decision(
                self.start_hidden.contains(&startup.terminal_view_id),
                ctx.has_built_scene_for_window(window_id),
                ctx.was_view_painted_in_last_frame(window_id, startup.terminal_view_id),
                now.duration_since(startup.queued_at),
            );
            match decision {
                StartupDecision::Start => ready.push(startup),
                StartupDecision::Wait => remaining.push_back(startup),
            }
        }
        self.queued = remaining;

        for startup in ready {
            self.start_hidden.remove(&startup.terminal_view_id);
            (startup.start)(ctx);
        }

        if !self.queued.is_empty() {
            self.schedule_pump(QUEUE_POLL_INTERVAL, ctx);
        }
    }
}

impl Entity for ShellStartupQueue {
    type Event = ();
}

impl SingletonEntity for ShellStartupQueue {}

#[cfg(test)]
#[path = "shell_startup_queue_tests.rs"]
mod tests;
