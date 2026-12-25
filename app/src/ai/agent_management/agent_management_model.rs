use std::collections::HashMap;

use instant::Instant;
use kikito_conversation::{Observation, Situation, StepKind};
use warp_core::features::FeatureFlag;
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::{
    AppContext, Entity, EntityId, ModelContext, ModelHandle, SingletonEntity, ViewHandle, WindowId,
};

use super::attention::{Activity, Announced, Decision, Moment, decide, outlives_work};
use super::claude_watch::{ClaudeObserved, ClaudeWatch};
use crate::BlocklistAIHistoryModel;
use crate::ai::active_agent_views_model::{ActiveAgentViewsEvent, ActiveAgentViewsModel};
use crate::ai::agent::conversation::{AIConversationId, ConversationStatus};
use crate::ai::agent_management::notifications::{
    NotificationCategory, NotificationId, NotificationItem, NotificationItems, NotificationOrigin,
    NotificationSourceAgent,
};
use crate::ai::artifacts::Artifact;
use crate::ai::blocklist::{BlocklistAIHistoryEvent, ConversationStatusUpdate, QueuedQueryModel};
use crate::terminal::cli_agent_sessions::{
    BlockedSource, CLIAgentSessionContext, CLIAgentSessionStatus, CLIAgentSessionsModel,
    CLIAgentSessionsModelEvent,
};
use crate::terminal::view::NotificationsTrigger;
use crate::terminal::{CLIAgent, TerminalView};
use crate::workspace::util::is_terminal_view_in_same_tab;
use crate::workspace::{Workspace, WorkspaceRegistry};

/// Singleton model responsible for triggering in-app notifications on blocking conversation
/// status updates and tracking/storing these notifications for the notifications mailbox.
/// Tracks and stores notifications for both warp agent conversations and other supported
/// cli agent sessions.
pub struct AgentNotificationsModel {
    notifications: NotificationItems,
    /// Artifacts accumulated during the current turn for each conversation.
    /// Drained into the notification when a terminal state fires, cleared on InProgress.
    pub(crate) pending_artifacts: HashMap<AIConversationId, Vec<Artifact>>,
    /// By the terminal where the agent runs.
    attention: HashMap<EntityId, Attention>,
    claude_watch: ModelHandle<ClaudeWatch>,
}

impl Entity for AgentNotificationsModel {
    type Event = AgentManagementEvent;
}

impl SingletonEntity for AgentNotificationsModel {}

impl AgentNotificationsModel {
    pub(crate) fn new(ctx: &mut ModelContext<Self>) -> Self {
        let history_model = BlocklistAIHistoryModel::handle(ctx);
        ctx.subscribe_to_model(&history_model, move |me, _, event, ctx| {
            me.handle_history_event(event, ctx);
        });

        let cli_sessions_model = CLIAgentSessionsModel::handle(ctx);
        ctx.subscribe_to_model(&cli_sessions_model, |me, _, event, ctx| {
            me.handle_cli_agent_session_event(event, ctx);
        });

        let active_views_model = ActiveAgentViewsModel::handle(ctx);
        ctx.subscribe_to_model(&active_views_model, |me, _, event, ctx| {
            me.handle_active_agent_views_changed(event, ctx);
        });

        let claude_watch = ctx.add_model(ClaudeWatch::new);
        ctx.subscribe_to_model(&claude_watch, |me, _, event, ctx| {
            me.handle_claude_observed(event, ctx);
        });

        Self {
            notifications: NotificationItems::default(),
            pending_artifacts: HashMap::new(),
            attention: HashMap::new(),
            claude_watch,
        }
    }

    pub(crate) fn notifications(&self) -> &NotificationItems {
        &self.notifications
    }

    pub(crate) fn mark_item_read(&mut self, id: NotificationId, ctx: &mut ModelContext<Self>) {
        if self.notifications.mark_item_read(id) {
            ctx.emit(AgentManagementEvent::NotificationUpdated);
        }
    }

    pub(crate) fn mark_all_items_read(&mut self, ctx: &mut ModelContext<Self>) {
        if self.notifications.mark_all_items_read() {
            ctx.emit(AgentManagementEvent::AllNotificationsMarkedRead);
        }
    }

    /// Marks all notifications from the given terminal view as read.
    pub(crate) fn mark_items_from_terminal_view_read(
        &mut self,
        terminal_view_id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) {
        if let Some(attention) = self.attention.get_mut(&terminal_view_id) {
            attention.announced = None;
        }
        if !FeatureFlag::HOANotifications.is_enabled() {
            return;
        }
        if self
            .notifications
            .mark_all_terminal_view_items_as_read(terminal_view_id)
        {
            ctx.emit(AgentManagementEvent::NotificationUpdated);
        }
    }

    fn handle_active_agent_views_changed(
        &mut self,
        event: &ActiveAgentViewsEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        if !FeatureFlag::HOANotifications.is_enabled() {
            return;
        }

        match event {
            ActiveAgentViewsEvent::ConversationClosed { conversation_id } => {
                // When a conversation is closed, clean up its notifications
                // (as there's no conversation to navigate to when you click said notifications).
                if self
                    .notifications
                    .remove_by_origin(NotificationOrigin::Conversation(*conversation_id))
                {
                    ctx.emit(AgentManagementEvent::NotificationUpdated);
                }
            }
            ActiveAgentViewsEvent::TerminalViewFocused
            | ActiveAgentViewsEvent::WindowClosed
            | ActiveAgentViewsEvent::AmbientSessionOpened { .. }
            | ActiveAgentViewsEvent::AmbientSessionClosed { .. } => {}
        }
    }

    fn handle_cli_agent_session_event(
        &mut self,
        event: &CLIAgentSessionsModelEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        match event {
            CLIAgentSessionsModelEvent::Ended {
                terminal_view_id, ..
            } => {
                self.forget_agent(*terminal_view_id);
                self.remove_notification_by_source(
                    NotificationOrigin::CLISession(*terminal_view_id),
                    ctx,
                );
            }
            CLIAgentSessionsModelEvent::Started { .. }
            | CLIAgentSessionsModelEvent::InputSessionChanged { .. }
            | CLIAgentSessionsModelEvent::SessionUpdated { .. } => {}
            CLIAgentSessionsModelEvent::StatusChanged {
                terminal_view_id,
                agent,
                status,
                session_context,
                ..
            } => {
                let notice = AgentNotice::from_status(*agent, status, session_context);
                self.receive_notice(*terminal_view_id, notice, Instant::now(), ctx);
            }
        }
    }

    fn handle_claude_observed(&mut self, event: &ClaudeObserved, ctx: &mut ModelContext<Self>) {
        // A plugin tells the same news with more detail.
        let relies_on_files = CLIAgentSessionsModel::as_ref(ctx)
            .session(event.terminal_view_id)
            .is_some_and(|session| !session.supports_rich_status());
        if relies_on_files && let Some(notice) = AgentNotice::from_observation(&event.observation) {
            self.receive_notice(event.terminal_view_id, notice, Instant::now(), ctx);
        }
    }

    fn forget_agent(&mut self, terminal_view_id: EntityId) {
        if let Some(Attention {
            pending: Some(pending),
            ..
        }) = self.attention.remove(&terminal_view_id)
        {
            pending.abort_timer();
        }
    }

    fn receive_notice(
        &mut self,
        terminal_view_id: EntityId,
        notice: AgentNotice,
        now: Instant,
        ctx: &mut ModelContext<Self>,
    ) {
        let attention = self.attention.entry(terminal_view_id).or_default();
        let mut since = now;
        if let Some(pending) = attention.pending.take() {
            if pending.notice.activity == notice.activity {
                since = pending.since;
            }
            pending.abort_timer();
        }
        attention.pending = Some(PendingNotice {
            notice,
            since,
            timer: None,
        });
        self.settle_notice(terminal_view_id, now, ctx);
    }

    fn settle_notice(
        &mut self,
        terminal_view_id: EntityId,
        now: Instant,
        ctx: &mut ModelContext<Self>,
    ) {
        let watched = is_terminal_view_watched(terminal_view_id, ctx);
        let still_busy = self.claude_watch.as_ref(ctx).is_busy(terminal_view_id);
        let Some(attention) = self.attention.get_mut(&terminal_view_id) else {
            return;
        };
        let Some(mut pending) = attention.pending.take() else {
            return;
        };
        let decision = decide(&Moment {
            activity: pending.notice.activity,
            prompt: pending.notice.prompt.as_deref(),
            held: now.saturating_duration_since(pending.since),
            still_busy,
            watched,
            announced: attention.announced.as_ref().map(|(notice, at)| Announced {
                activity: notice.activity,
                prompt: notice.prompt.clone(),
                age: now.saturating_duration_since(*at),
            }),
        });
        match decision {
            Decision::Withdraw => {
                attention
                    .announced
                    .take_if(|(notice, _)| !outlives_work(notice.activity, watched));
                self.remove_notification_by_source(
                    NotificationOrigin::CLISession(terminal_view_id),
                    ctx,
                );
            }
            Decision::Wait(time) => {
                pending.abort_timer();
                pending.timer = Some(ctx.spawn_abortable(
                    Timer::after(time),
                    move |me, _, ctx| me.settle_notice(terminal_view_id, Instant::now(), ctx),
                    |_, _| {},
                ));
                attention.pending = Some(pending);
            }
            Decision::Record => {
                attention.announced = None;
                self.show_notice(terminal_view_id, pending.notice, decision, ctx);
            }
            Decision::Merge => self.show_notice(terminal_view_id, pending.notice, decision, ctx),
            Decision::Announce => {
                attention.announced = Some((pending.notice.clone(), now));
                self.show_notice(terminal_view_id, pending.notice, decision, ctx);
            }
        }
    }

    fn show_notice(
        &mut self,
        terminal_view_id: EntityId,
        notice: AgentNotice,
        decision: Decision,
        ctx: &mut ModelContext<Self>,
    ) {
        if decision == Decision::Announce
            && let Some(terminal) = find_terminal_view_by_id(terminal_view_id, ctx)
        {
            terminal.update(ctx, |terminal, ctx| {
                terminal.send_cli_agent_desktop_notification(
                    notice.agent,
                    notice.trigger(),
                    notice.title.clone(),
                    notice.message.clone(),
                    ctx,
                );
            });
        }
        if !FeatureFlag::HOANotifications.is_enabled() {
            return;
        }
        let metadata = TerminalViewMetadata::lookup(terminal_view_id, ctx);
        let item = NotificationItem::new(
            notice.title,
            notice.message,
            notice.category,
            NotificationSourceAgent::CLI {
                agent: notice.agent,
                is_ambient: metadata.is_ambient,
            },
            NotificationOrigin::CLISession(terminal_view_id),
            decision == Decision::Record,
            terminal_view_id,
            vec![],
            metadata.branch,
        );
        if decision == Decision::Merge {
            self.notifications.merge(item);
            ctx.emit(AgentManagementEvent::NotificationUpdated);
        } else {
            let id = item.id;
            self.notifications.push(item);
            ctx.emit(AgentManagementEvent::NotificationAdded { id });
        }
    }

    fn handle_history_event(
        &mut self,
        event: &BlocklistAIHistoryEvent,
        ctx: &mut ModelContext<Self>,
    ) {
        // When a conversation is deleted or removed, clean up its notification and pending artifacts.
        if let BlocklistAIHistoryEvent::DeletedConversation {
            conversation_id, ..
        }
        | BlocklistAIHistoryEvent::RemoveConversation {
            conversation_id, ..
        } = event
        {
            if FeatureFlag::HOANotifications.is_enabled() {
                self.pending_artifacts.remove(conversation_id);
                self.remove_notification_by_source(
                    NotificationOrigin::Conversation(*conversation_id),
                    ctx,
                );
            }
            return;
        }

        // Accumulate artifacts as they arrive during the conversation.
        if let BlocklistAIHistoryEvent::UpdatedConversationArtifacts {
            conversation_id,
            artifact,
            ..
        } = event
        {
            if FeatureFlag::HOANotifications.is_enabled() {
                self.pending_artifacts
                    .entry(*conversation_id)
                    .or_default()
                    .push(artifact.clone());
            }
            return;
        }

        let BlocklistAIHistoryEvent::UpdatedConversationStatus {
            terminal_surface_id,
            conversation_id,
            // We shouldn't trigger toasts when restoring conversations on startup.
            update: ConversationStatusUpdate::Changed { .. },
            ..
        } = event
        else {
            return;
        };

        let ai_history_model = BlocklistAIHistoryModel::as_ref(ctx);
        let Some(updated_conversation) = ai_history_model.conversation(conversation_id) else {
            return;
        };

        if updated_conversation.should_exclude_from_navigation() {
            return;
        }

        let status = updated_conversation.status().clone();
        let latest_query = updated_conversation.latest_user_query();
        if FeatureFlag::HOANotifications.is_enabled() {
            self.handle_history_event_for_mailbox(
                &status,
                *conversation_id,
                latest_query,
                *terminal_surface_id,
                ctx,
            );
            // The new mailbox path handled the event — skip the legacy toast path below.
            return;
        }

        if !status.should_trigger_notification() {
            return;
        }

        if is_terminal_view_visible(*terminal_surface_id, ctx) {
            return;
        }

        let Some((window_id, tab_index)) =
            window_and_tab_idx_id_for_conversation(*conversation_id, ctx)
        else {
            return;
        };

        ctx.emit(AgentManagementEvent::ConversationNeedsAttention {
            window_id,
            tab_index,
            terminal_view_id: *terminal_surface_id,
            conversation_id: *conversation_id,
        });
    }

    fn handle_history_event_for_mailbox(
        &mut self,
        status: &ConversationStatus,
        conversation_id: AIConversationId,
        latest_query: Option<String>,
        terminal_view_id: EntityId,
        ctx: &mut ModelContext<Self>,
    ) {
        let origin = NotificationOrigin::Conversation(conversation_id);

        // If the conversation view is no longer open, don't create notifications for it
        // (there's nothing to navigate to when clicking them).
        if !ActiveAgentViewsModel::as_ref(ctx).is_conversation_open(conversation_id, ctx) {
            self.pending_artifacts.remove(&conversation_id);
            self.remove_notification_by_source(origin, ctx);
            return;
        }

        let title = latest_query.unwrap_or_else(|| "Agent task".to_owned());
        let metadata = TerminalViewMetadata::lookup(terminal_view_id, ctx);
        let oz_agent = NotificationSourceAgent::Oz {
            is_ambient: metadata.is_ambient,
        };

        match status {
            // When the agent resumes its work (or is automatically recovering from a
            // transient failure), clear stale notifications.
            ConversationStatus::InProgress | ConversationStatus::TransientError => {
                self.remove_notification_by_source(origin, ctx);
            }
            ConversationStatus::Success => {
                // Suppress the completion notification when a queued follow-up prompt will
                // auto-send as soon as this conversation finishes. The conversation isn't
                // really in a stopped state, so the notification would be noisy. Pending
                // artifacts are left intact so they roll into the notification fired when the
                // conversation eventually finishes with an empty queue.
                if QueuedQueryModel::as_ref(ctx).has_autofireable_prompt(conversation_id) {
                    return;
                }
                let artifacts = self.flush_pending_artifacts(conversation_id);
                self.add_notification(
                    title,
                    "Task completed.".to_owned(),
                    NotificationCategory::Complete,
                    oz_agent,
                    origin,
                    terminal_view_id,
                    artifacts,
                    metadata.branch,
                    ctx,
                );
            }
            ConversationStatus::Cancelled => {
                let artifacts = self.flush_pending_artifacts(conversation_id);
                self.add_notification(
                    title,
                    "Task was cancelled.".to_owned(),
                    NotificationCategory::Complete,
                    oz_agent,
                    origin,
                    terminal_view_id,
                    artifacts,
                    metadata.branch,
                    ctx,
                );
            }
            ConversationStatus::Blocked { blocked_action } => {
                self.add_notification(
                    title,
                    blocked_action.clone(),
                    NotificationCategory::Request,
                    oz_agent,
                    origin,
                    terminal_view_id,
                    vec![],
                    metadata.branch,
                    ctx,
                );
            }
            ConversationStatus::Error => {
                let artifacts = self.flush_pending_artifacts(conversation_id);
                self.add_notification(
                    title,
                    "Something went wrong.".to_owned(),
                    NotificationCategory::Error,
                    oz_agent,
                    origin,
                    terminal_view_id,
                    artifacts,
                    metadata.branch,
                    ctx,
                );
            }
            // Yielded conversations are still active; mirror the
            // InProgress arm and clear any stale notification for this
            // origin.
            ConversationStatus::WaitingForEvents => {
                self.remove_notification_by_source(origin, ctx);
            }
        }
    }

    /// Removes the existing notification for the given source (if any) and emits an update event.
    fn remove_notification_by_source(
        &mut self,
        origin: NotificationOrigin,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.notifications.remove_by_origin(origin) {
            ctx.emit(AgentManagementEvent::NotificationUpdated);
        }
    }

    /// Drains and returns the pending artifacts for a conversation.
    pub(crate) fn flush_pending_artifacts(
        &mut self,
        conversation_id: AIConversationId,
    ) -> Vec<Artifact> {
        self.pending_artifacts
            .remove(&conversation_id)
            .unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn add_notification(
        &mut self,
        title: String,
        message: String,
        category: NotificationCategory,
        agent: NotificationSourceAgent,
        origin: NotificationOrigin,
        terminal_view_id: EntityId,
        artifacts: Vec<Artifact>,
        branch: Option<String>,
        ctx: &mut ModelContext<Self>,
    ) {
        let is_visible = is_terminal_view_visible(terminal_view_id, ctx);
        let item = NotificationItem::new(
            title,
            message,
            category,
            agent,
            origin,
            is_visible,
            terminal_view_id,
            artifacts,
            branch,
        );

        let id = item.id;
        self.notifications.push(item);
        ctx.emit(AgentManagementEvent::NotificationAdded { id });
    }
}

/// What an agent of a terminal has to tell.
#[derive(Clone, Debug)]
struct AgentNotice {
    agent: CLIAgent,
    activity: Activity,
    category: NotificationCategory,
    prompt: Option<String>,
    title: String,
    message: String,
}

struct PendingNotice {
    notice: AgentNotice,
    since: Instant,
    timer: Option<SpawnedFutureHandle>,
}

impl PendingNotice {
    fn abort_timer(&self) {
        if let Some(timer) = &self.timer {
            timer.abort();
        }
    }
}

#[derive(Default)]
struct Attention {
    pending: Option<PendingNotice>,
    /// The last notice that interrupted the person, until they look at the terminal.
    announced: Option<(AgentNotice, Instant)>,
}

impl AgentNotice {
    fn new(
        agent: CLIAgent,
        activity: Activity,
        prompt: Option<String>,
        title: Option<String>,
        message: Option<String>,
    ) -> Self {
        let name = agent.display_name();
        let (category, default_title, default_message) = match activity {
            Activity::NeedsPermission | Activity::NeedsAnswer => (
                NotificationCategory::Request,
                format!("{name} precisa de você"),
                "Esperando sua resposta.",
            ),
            Activity::Failed => (
                NotificationCategory::Error,
                format!("{name} parou com erro"),
                "O agente encontrou um erro.",
            ),
            Activity::Working | Activity::Finished | Activity::Interrupted => (
                NotificationCategory::Complete,
                format!("{name} terminou"),
                "Tarefa concluída.",
            ),
        };
        Self {
            agent,
            activity,
            category,
            title: title.unwrap_or(default_title),
            message: message
                .filter(|message| !message.trim().is_empty())
                .unwrap_or_else(|| default_message.to_owned()),
            prompt,
        }
    }

    fn from_status(
        agent: CLIAgent,
        status: &CLIAgentSessionStatus,
        context: &CLIAgentSessionContext,
    ) -> Self {
        let (activity, message) = match status {
            CLIAgentSessionStatus::InProgress => (Activity::Working, None),
            CLIAgentSessionStatus::Cancelled => (Activity::Interrupted, None),
            CLIAgentSessionStatus::Success => (Activity::Finished, context.response.clone()),
            CLIAgentSessionStatus::Failed {
                error_type,
                message,
            } => {
                let message = match (message, error_type) {
                    (Some(message), Some(kind)) => Some(format!("{kind}: {message}")),
                    (Some(text), None) | (None, Some(text)) => Some(text.clone()),
                    (None, None) => None,
                };
                (Activity::Failed, message)
            }
            CLIAgentSessionStatus::Blocked { message, source } => {
                let activity = match source {
                    BlockedSource::PermissionRequest => Activity::NeedsPermission,
                    BlockedSource::QuestionAsked | BlockedSource::NeedsInput => {
                        Activity::NeedsAnswer
                    }
                };
                (activity, message.clone())
            }
        };
        Self::new(
            agent,
            activity,
            context.latest_user_prompt(),
            context.display_title(),
            message,
        )
    }

    /// `None` when there is nothing to tell nor to withdraw.
    fn from_observation(observation: &Observation) -> Option<Self> {
        let (activity, message) = match &observation.situation {
            Situation::Idle => return None,
            Situation::Working => (Activity::Working, None),
            Situation::Interrupted => (Activity::Interrupted, None),
            Situation::Permission(step) => {
                let action = match step.kind {
                    StepKind::Run => "rodar",
                    StepKind::Edit => "editar",
                    StepKind::Read => "ler",
                    StepKind::Search => "buscar",
                    StepKind::Web => "acessar",
                    StepKind::Agent => "chamar o agente",
                    StepKind::Question | StepKind::Other => "usar",
                };
                let message = format!("Quer {action}: {}", step.target);
                (Activity::NeedsPermission, Some(message))
            }
            Situation::Question(question) => (Activity::NeedsAnswer, Some(question.clone())),
            Situation::Waiting => (Activity::NeedsAnswer, None),
            Situation::Finished { answer } => (Activity::Finished, answer.clone()),
            Situation::Failed { message } => (Activity::Failed, Some(message.clone())),
        };
        let prompt = observation.prompt.clone();
        Some(Self::new(
            CLIAgent::Claude,
            activity,
            prompt.clone(),
            prompt,
            message,
        ))
    }

    fn trigger(&self) -> NotificationsTrigger {
        match self.category {
            NotificationCategory::Request => NotificationsTrigger::NeedsAttention,
            NotificationCategory::Complete => NotificationsTrigger::AgentTaskCompleted(true),
            NotificationCategory::Error => NotificationsTrigger::AgentTaskCompleted(false),
        }
    }
}

#[derive(Clone, Debug)]
pub enum AgentManagementEvent {
    /// A Warp-native conversation needs attention and is not visible in the current window/tab.
    ConversationNeedsAttention {
        window_id: WindowId,
        tab_index: usize,
        terminal_view_id: EntityId,
        conversation_id: AIConversationId,
    },
    /// A new notification was added to the persistent notification center.
    NotificationAdded { id: NotificationId },
    /// A notification's read state changed.
    NotificationUpdated,
    /// All notifications were marked as read.
    AllNotificationsMarkedRead,
}

impl ConversationStatus {
    /// Returns true if the updating the conversation with this status should trigger some
    /// notification to the user.
    ///
    /// Exhaustive match so a new `ConversationStatus` variant forces a
    /// deliberate decision about whether it should fire a notification.
    pub fn should_trigger_notification(&self) -> bool {
        match self {
            ConversationStatus::Success
            | ConversationStatus::Blocked { .. }
            | ConversationStatus::Error => true,
            // Streaming hasn't reached a notable state; a recovering or
            // yielded conversation is still active; user-cancellations are
            // self-evident.
            ConversationStatus::InProgress
            | ConversationStatus::TransientError
            | ConversationStatus::WaitingForEvents
            | ConversationStatus::Cancelled => false,
        }
    }
}

fn is_terminal_view_visible(terminal_view_id: EntityId, app: &AppContext) -> bool {
    let Some(active_id) = active_focused_terminal_id(app) else {
        return false;
    };
    active_id == terminal_view_id
        || is_terminal_view_in_same_tab(&active_id, &terminal_view_id, app)
}

/// Whether the person has this terminal in front of them, with no screen of the project over it.
fn is_terminal_view_watched(terminal_view_id: EntityId, app: &AppContext) -> bool {
    is_terminal_view_visible(terminal_view_id, app)
        && app
            .windows()
            .active_window()
            .and_then(|window_id| WorkspaceRegistry::as_ref(app).get(window_id, app))
            .is_some_and(|workspace| workspace.as_ref(app).shows_active_tab(app))
}

fn window_and_tab_idx_id_for_conversation(
    conversation_id: AIConversationId,
    app: &AppContext,
) -> Option<(WindowId, usize)> {
    WorkspaceRegistry::as_ref(app)
        .all_workspaces(app)
        .iter()
        .find_map(|(window_id, workspace_handle)| {
            workspace_handle
                .as_ref(app)
                .tab_views()
                .enumerate()
                .find_map(|(tab_idx, pane_group)| {
                    pane_group
                        .as_ref(app)
                        .terminal_pane_ids()
                        .filter_map(|pane_id| {
                            pane_group
                                .as_ref(app)
                                .terminal_view_from_pane_id(pane_id, app)
                        })
                        .find_map(|terminal_view| {
                            let terminal_view_conversation_id =
                                terminal_view.as_ref(app).active_conversation_id(app)?;
                            (terminal_view_conversation_id == conversation_id)
                                .then_some((*window_id, tab_idx))
                        })
                })
        })
}

/// Per-notification metadata derived from a single [`TerminalView`] lookup. Both fields
/// are read on the same emit path, so we resolve the view once and pass the projection
/// down rather than walking the workspace tree for each.
struct TerminalViewMetadata {
    is_ambient: bool,
    branch: Option<String>,
}

impl TerminalViewMetadata {
    fn lookup(terminal_view_id: EntityId, app: &AppContext) -> Self {
        let Some(terminal_view) = find_terminal_view_by_id(terminal_view_id, app) else {
            return Self {
                is_ambient: false,
                branch: None,
            };
        };
        let view = terminal_view.as_ref(app);
        Self {
            is_ambient: view.is_ambient_agent_session(app),
            branch: view.current_git_branch(app),
        }
    }
}

pub(super) fn find_terminal_view_by_id(
    terminal_view_id: EntityId,
    app: &AppContext,
) -> Option<ViewHandle<TerminalView>> {
    for (_, workspace_handle) in WorkspaceRegistry::as_ref(app).all_workspaces(app) {
        for pane_group in workspace_handle.as_ref(app).tab_views() {
            let pane_group = pane_group.as_ref(app);
            for pane_id in pane_group.terminal_pane_ids() {
                if let Some(terminal_view) = pane_group.terminal_view_from_pane_id(pane_id, app)
                    && terminal_view.id() == terminal_view_id
                {
                    return Some(terminal_view);
                }
            }
        }
    }
    None
}

fn active_focused_terminal_id(app: &AppContext) -> Option<EntityId> {
    let active_window = app.windows().active_window()?;
    let workspace = app
        .views_of_type::<Workspace>(active_window)
        .and_then(|views| views.first().cloned())?;

    let workspace = workspace.as_ref(app);
    workspace.active_terminal_id(app)
}

#[cfg(test)]
#[path = "agent_management_model_tests.rs"]
mod tests;
