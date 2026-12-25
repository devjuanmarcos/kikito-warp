//! The "Uso do Claude" side panel: tokens and estimated cost by project, model and conversation.

mod render;
mod summary;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use kikito_conversation::{Account, History, Row, claude_folder, limits_folder};
use warpui::r#async::{SpawnedFutureHandle, Timer};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
};

use self::summary::Period;
use super::claude_accounts::{find_accounts, read_each};
use crate::appearance::Appearance;
use crate::containers::Scope;
use crate::local_workspace::model::{ProjectId, WorkspaceModel};
use crate::workspace::action::WorkspaceAction;

/// How often the open panel looks for new lines in the transcripts.
const POLL_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UsageAction {
    Close,
    SetScope(Scope),
    SetAccount(Option<PathBuf>),
    SetPeriod(Period),
}

pub(crate) struct UsagePanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    loaded: bool,
    accounts: Vec<Account>,
    rows: Vec<Row>,
    error: Option<String>,
    /// Out while a refresh runs in the background.
    history: Option<History>,
    reading: bool,
    scope: Scope,
    /// Settings folder of the only account shown, if one was chosen.
    account: Option<PathBuf>,
    period: Period,
    poll_task: Option<SpawnedFutureHandle>,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl UsagePanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |_, _, ctx| ctx.notify());
        Self {
            workspace_model,
            visible: false,
            loaded: false,
            accounts: Vec::new(),
            rows: Vec::new(),
            error: None,
            history: None,
            reading: false,
            scope: Scope::Project,
            account: None,
            period: Period::Week,
            poll_task: None,
            width: resizable_state_handle(400.),
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    /// Follows the transcripts only while the panel is shown.
    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if let Some(task) = self.poll_task.take() {
            task.abort();
        }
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

    fn selected_project(&self, app: &AppContext) -> Option<ProjectId> {
        self.workspace_model.as_ref(app).selected_project()
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        // A read that goes on after the panel closes keeps what it already did.
        if self.reading {
            return;
        }
        let (Some(claude), Some(folder)) = (claude_folder(), limits_folder()) else {
            self.loaded = true;
            self.error = Some("Não achei a pasta do usuário.".to_owned());
            return;
        };
        self.reading = true;
        let history = self.history.take();
        ctx.spawn(
            async move {
                let mut history = history.unwrap_or_else(|| History::load(folder.join("uso")));
                let accounts = find_accounts(&claude);
                let error = read_each(&accounts, |claude| history.refresh(claude));
                let rows: Vec<Row> = accounts
                    .iter()
                    .flat_map(|account| history.rows(&account.claude))
                    .collect();
                (history, accounts, rows, error)
            },
            |me, (history, accounts, rows, error), ctx| {
                me.reading = false;
                me.history = Some(history);
                if !me.loaded || me.rows != rows || me.accounts != accounts || me.error != error {
                    me.loaded = true;
                    me.accounts = accounts;
                    me.rows = rows;
                    me.error = error;
                    ctx.notify();
                }
                if me.visible {
                    me.poll_task = Some(ctx.spawn(Timer::after(POLL_INTERVAL), |me, _, ctx| {
                        me.poll_task = None;
                        if me.visible {
                            me.refresh(ctx);
                        }
                    }));
                }
            },
        );
    }
}

impl Entity for UsagePanel {
    type Event = ();
}

impl View for UsagePanel {
    fn ui_name() -> &'static str {
        "UsagePanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for UsagePanel {
    type Action = UsageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            UsageAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceUsage)
            }
            UsageAction::SetScope(scope) => {
                self.scope = *scope;
                self.scroll = ClippedScrollStateHandle::default();
            }
            UsageAction::SetAccount(account) => {
                self.account = account.clone();
                self.scroll = ClippedScrollStateHandle::default();
            }
            UsageAction::SetPeriod(period) => {
                self.period = *period;
                self.scroll = ClippedScrollStateHandle::default();
            }
        }
        ctx.notify();
    }
}
