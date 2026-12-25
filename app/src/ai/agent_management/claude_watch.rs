use std::collections::HashMap;
use std::time::Duration;

use kikito_conversation::{Observation, SessionWatch, Situation, claude_folder};
use warpui::r#async::Timer;
use warpui::{Entity, EntityId, ModelContext, SingletonEntity};

use super::agent_management_model::find_terminal_view_by_id;
use crate::terminal::CLIAgent;
use crate::terminal::cli_agent_sessions::{CLIAgentSessionsModel, CLIAgentSessionsModelEvent};

const POLL_INTERVAL: Duration = Duration::from_secs(2);

pub(super) struct ClaudeObserved {
    pub terminal_view_id: EntityId,
    pub observation: Observation,
}

struct Watched {
    /// Tells apart two sessions that ran one after the other in the same terminal.
    number: u64,
    /// Out while a read runs in the background.
    watch: Option<SessionWatch>,
    last: Option<Observation>,
}

/// Follows the state that local Claude Code sessions write to disk, which needs no plugin.
pub(super) struct ClaudeWatch {
    sessions: HashMap<EntityId, Watched>,
    next_number: u64,
    polling: bool,
}

impl Entity for ClaudeWatch {
    type Event = ClaudeObserved;
}

impl ClaudeWatch {
    pub(super) fn new(ctx: &mut ModelContext<Self>) -> Self {
        ctx.subscribe_to_model(
            &CLIAgentSessionsModel::handle(ctx),
            |me, _, event, ctx| match event {
                CLIAgentSessionsModelEvent::Started {
                    terminal_view_id,
                    agent: CLIAgent::Claude,
                } => me.follow(*terminal_view_id, ctx),
                CLIAgentSessionsModelEvent::Ended {
                    terminal_view_id, ..
                } => {
                    me.sessions.remove(terminal_view_id);
                }
                CLIAgentSessionsModelEvent::Started { .. }
                | CLIAgentSessionsModelEvent::StatusChanged { .. }
                | CLIAgentSessionsModelEvent::InputSessionChanged { .. }
                | CLIAgentSessionsModelEvent::SessionUpdated { .. } => {}
            },
        );
        Self {
            sessions: HashMap::new(),
            next_number: 0,
            polling: false,
        }
    }

    pub(super) fn is_busy(&self, terminal_view_id: EntityId) -> bool {
        self.sessions
            .get(&terminal_view_id)
            .and_then(|session| session.last.as_ref())
            .is_some_and(|last| last.situation == Situation::Working)
    }

    fn follow(&mut self, terminal_view_id: EntityId, ctx: &mut ModelContext<Self>) {
        self.sessions.insert(
            terminal_view_id,
            Watched {
                number: self.next_number,
                watch: None,
                last: None,
            },
        );
        self.next_number += 1;
        if !self.polling {
            self.polling = true;
            self.schedule(ctx);
        }
    }

    fn schedule(&mut self, ctx: &mut ModelContext<Self>) {
        ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| me.poll(ctx));
    }

    fn poll(&mut self, ctx: &mut ModelContext<Self>) {
        if self.sessions.is_empty() {
            self.polling = false;
            return;
        }
        let mut watches = Vec::new();
        for (terminal_view_id, session) in &mut self.sessions {
            let watch = session.watch.take().or_else(|| {
                // Only a local session has a shell here.
                let terminal = find_terminal_view_by_id(*terminal_view_id, ctx)?;
                let shell = terminal.as_ref(ctx).claude_shell(ctx)?;
                Some(SessionWatch::new(claude_folder()?, shell))
            });
            if let Some(watch) = watch {
                watches.push((*terminal_view_id, session.number, watch));
            }
        }
        if watches.is_empty() {
            self.schedule(ctx);
            return;
        }
        ctx.spawn(
            async move {
                watches
                    .into_iter()
                    .map(|(terminal_view_id, number, mut watch)| {
                        let observation = watch.read();
                        (terminal_view_id, number, watch, observation)
                    })
                    .collect::<Vec<_>>()
            },
            |me, reads, ctx| {
                for (terminal_view_id, number, watch, observation) in reads {
                    let Some(session) = me
                        .sessions
                        .get_mut(&terminal_view_id)
                        .filter(|session| session.number == number)
                    else {
                        continue;
                    };
                    session.watch = Some(watch);
                    if let Some(observation) = observation
                        && session.last.as_ref() != Some(&observation)
                    {
                        session.last = Some(observation.clone());
                        ctx.emit(ClaudeObserved {
                            terminal_view_id,
                            observation,
                        });
                    }
                }
                me.schedule(ctx);
            },
        );
    }
}
