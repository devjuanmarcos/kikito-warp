//! The part of the workspace that shows the tasks panel and opens its terminals.

use std::collections::HashMap;
use std::sync::Arc;

use warp_core::features::FeatureFlag;
use warpui::{
    AppContext, EntityId, SingletonEntity as _, TypedActionView as _, ViewContext, ViewHandle,
};

use super::{TaskLaunch, TasksEvent, TasksPanel};
use crate::pane_group::{self, NewTerminalOptions, PaneGroup, PanesLayout};
#[cfg(feature = "local_tty")]
use crate::terminal::local_tty::shell_startup_queue::ShellStartupQueue;
use crate::workspace::action::WorkspaceAction;
use crate::workspace::view::Workspace;

impl Workspace {
    pub(in crate::workspace::view) fn toggle_local_workspace_tasks(
        &mut self,
        ctx: &mut ViewContext<Self>,
    ) {
        if self.local_workspace_tasks_open {
            self.hide_local_workspace_tasks(ctx);
        } else {
            self.show_local_workspace_tasks(ctx);
        }
    }

    fn show_local_workspace_tasks(&mut self, ctx: &mut ViewContext<Self>) {
        if !FeatureFlag::KikitoTasks.is_enabled() || self.local_workspace_tasks_open {
            return;
        }
        self.set_local_workspace_source_control_open(false, ctx);
        self.set_local_workspace_containers_open(false, ctx);
        self.set_local_workspace_designs_open(false, ctx);
        self.set_local_workspace_environments_open(false, ctx);
        self.set_local_workspace_pull_requests_open(false, ctx);
        self.set_local_workspace_archive_open(false, ctx);
        self.set_local_workspace_copies_open(false, ctx);
        self.set_local_workspace_database_open(false, ctx);
        if self.local_workspace_tasks.is_none() {
            let model = self.local_workspace.clone();
            let panel = ctx.add_typed_action_view(|ctx| TasksPanel::new(model, ctx));
            ctx.subscribe_to_view(&panel, |me, _, event, ctx| match event {
                TasksEvent::FocusReleased => me.focus_active_tab(ctx),
            });
            self.local_workspace_tasks = Some(panel);
        }
        self.local_workspace_tasks_open = true;
        if let Some(panel) = &self.local_workspace_tasks {
            panel.update(ctx, |panel, ctx| panel.set_visible(true, ctx));
        }
        ctx.notify();
    }

    /// Running tasks go on while the panel is hidden.
    pub(in crate::workspace::view) fn hide_local_workspace_tasks(
        &mut self,
        ctx: &mut ViewContext<Self>,
    ) {
        if !self.local_workspace_tasks_open {
            return;
        }
        self.local_workspace_tasks_open = false;
        if let Some(panel) = &self.local_workspace_tasks {
            panel.update(ctx, |panel, ctx| panel.set_visible(false, ctx));
        }
        ctx.notify();
    }

    pub(in crate::workspace::view) fn local_task_terminals(
        &self,
        app: &AppContext,
    ) -> Vec<ViewHandle<PaneGroup>> {
        self.local_workspace_tasks
            .as_ref()
            .map(|panel| panel.as_ref(app).terminals().cloned().collect())
            .unwrap_or_default()
    }

    /// Shows the task that runs in this pane group. False when none does.
    pub(in crate::workspace::view) fn show_local_task_terminal(
        &mut self,
        pane_group: EntityId,
        ctx: &mut ViewContext<Self>,
    ) -> bool {
        let Some(panel) = self.local_workspace_tasks.clone() else {
            return false;
        };
        let Some(folder) = panel.as_ref(ctx).project_of_terminal(pane_group) else {
            return false;
        };
        let model = self.local_workspace.as_ref(ctx);
        let project = model
            .projects()
            .find(|project| folder.as_os_str() == project.path.as_str())
            .map(|project| project.id);
        if let Some(project) = project.filter(|project| model.selected_project() != Some(*project))
        {
            self.handle_action(&WorkspaceAction::SelectLocalWorkspaceProject(project), ctx);
        }
        self.show_local_workspace_tasks(ctx);
        panel.update(ctx, |panel, ctx| panel.show_terminal(pane_group, ctx));
        true
    }

    /// Runs the task in a terminal that lives in the tasks panel instead of in a tab.
    pub(in crate::workspace::view) fn open_local_task_terminal(
        &mut self,
        launch: &TaskLaunch,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(panel) = self.local_workspace_tasks.clone() else {
            return;
        };
        if !panel.as_ref(ctx).wants(launch.run_id) {
            return;
        }
        let options = NewTerminalOptions {
            initial_directory: Some(launch.folder.clone()),
            hide_homepage: true,
            ..Default::default()
        };
        // A new pane group may ask for the keyboard, which would take it from who is typing.
        let window_id = ctx.window_id();
        ctx.set_suppress_focus_for_window(Some(window_id));
        let pane_group = ctx.add_typed_action_view(|ctx| {
            PaneGroup::new_with_panes_layout(
                self.tips_completed.clone(),
                self.user_default_shell_unsupported_banner_model_handle
                    .clone(),
                self.server_api.clone(),
                PanesLayout::SingleTerminal(Box::new(options)),
                Arc::new(HashMap::new()),
                None,
                ctx,
            )
        });
        // Focus requests are effects, which run after this update and before the spawned task.
        ctx.spawn(async {}, |_, _, ctx| {
            ctx.set_suppress_focus_for_window(None)
        });
        ctx.subscribe_to_view(&pane_group, |me, pane_group, event, ctx| {
            me.handle_task_terminal_event(pane_group, event, ctx)
        });
        let Some(terminal) = pane_group.as_ref(ctx).active_session_view(ctx) else {
            return;
        };
        #[cfg(feature = "local_tty")]
        if ctx.has_singleton_model::<ShellStartupQueue>() {
            ShellStartupQueue::handle(ctx)
                .update(ctx, |queue, _| queue.start_while_hidden(terminal.id()));
        }
        terminal.update(ctx, |terminal, ctx| {
            terminal.set_pending_command_queue(vec![launch.command.clone()], ctx)
        });
        panel.update(ctx, |panel, ctx| {
            panel.attach_terminal(launch.run_id, pane_group, &terminal, ctx)
        });
    }

    fn handle_task_terminal_event(
        &mut self,
        pane_group: ViewHandle<PaneGroup>,
        event: &pane_group::Event,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(panel) = self.local_workspace_tasks.clone() else {
            return;
        };
        match event {
            pane_group::Event::Exited { .. } => panel.update(ctx, |panel, ctx| {
                panel.on_terminal_closed(pane_group.id(), ctx)
            }),
            // About the tab of a pane group, which this one doesn't have.
            pane_group::Event::AppStateChanged
            | pane_group::Event::ActiveSessionChanged
            | pane_group::Event::PaneTitleUpdated
            | pane_group::Event::SyncInput(_)
            | pane_group::Event::TerminalViewStateChanged
            | pane_group::Event::PaneFocused
            | pane_group::Event::RepoChanged
            | pane_group::Event::FocusPaneGroup
            | pane_group::Event::FocusPane { .. }
            | pane_group::Event::DroppedOnTabBar { .. }
            | pane_group::Event::SwitchTabFocusAndMovePane { .. }
            | pane_group::Event::UpdateHoveredTabIndex { .. }
            | pane_group::Event::ClearHoveredTabIndex => {}
            _ => self.handle_file_tree_event(pane_group, event, ctx),
        }
    }
}
