//! The "Conversas do Claude" side panel: searches every conversation on disk and reopens one.

mod render;

pub(super) use render::when;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kikito_conversation::{Account, Archive, Results, claude_folder, limits_folder};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use super::claude_accounts::{find_accounts, read_each};
use super::project_folders::{owner, project_folders};
use crate::appearance::Appearance;
use crate::containers::Scope;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::local_workspace::model::{ProjectId, WorkspaceModel};
use crate::workspace::action::WorkspaceAction;

const MAXIMUM_RESULTS: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ArchiveAction {
    Close,
    SetScope(Scope),
    SetAccount(Option<PathBuf>),
    Reopen {
        claude: PathBuf,
        session: String,
        folder: PathBuf,
    },
}

pub(crate) struct ArchivePanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    /// Out while a search runs in the background.
    archive: Option<Archive>,
    searching: bool,
    /// The query or a filter changed while a search was running.
    outdated: bool,
    results: Option<Results>,
    error: Option<String>,
    notice: Option<String>,
    project: Option<ProjectId>,
    scope: Scope,
    accounts: Vec<Account>,
    /// Settings folder of the only account shown, if one was chosen.
    account: Option<PathBuf>,
    search_input: ViewHandle<EditorView>,
    search: String,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl ArchivePanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let project = workspace_model.as_ref(ctx).selected_project();
        Self {
            workspace_model,
            visible: false,
            archive: None,
            searching: false,
            outdated: false,
            results: None,
            error: None,
            notice: None,
            project,
            scope: Scope::All,
            accounts: Vec::new(),
            account: None,
            search_input: Self::search_input(ctx),
            search: String::new(),
            width: resizable_state_handle(400.),
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn search_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(11.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text("Buscar no que você e o Claude escreveram", ctx)
        });
        ctx.subscribe_to_view(&editor, |me, editor_view, event, ctx| {
            if let EditorEvent::Edited(_) = event {
                let search = editor_view.as_ref(ctx).buffer_text(ctx);
                if me.search != search {
                    me.search = search;
                    me.search_again(ctx);
                }
            }
        });
        editor
    }

    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.notice = None;
        if visible {
            self.refresh(ctx);
        }
        ctx.notify();
    }

    pub(crate) fn focus_search(&self, ctx: &mut ViewContext<Self>) {
        ctx.focus(&self.search_input);
    }

    pub(crate) fn set_notice(&mut self, notice: Option<String>, ctx: &mut ViewContext<Self>) {
        self.notice = notice;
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
        let project = self.workspace_model.as_ref(ctx).selected_project();
        if self.project == project {
            return;
        }
        self.project = project;
        match self.scope {
            Scope::Project if self.visible => self.search_again(ctx),
            Scope::Project | Scope::All => {}
        }
    }

    fn search_again(&mut self, ctx: &mut ViewContext<Self>) {
        self.notice = None;
        self.scroll = ClippedScrollStateHandle::default();
        self.refresh(ctx);
        ctx.notify();
    }

    /// Reads what is new in the conversations and searches them.
    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        if self.searching {
            self.outdated = true;
            return;
        }
        let (Some(claude), Some(folder)) = (claude_folder(), limits_folder()) else {
            self.error = Some("Não achei a pasta do usuário.".to_owned());
            return;
        };
        self.searching = true;
        self.outdated = false;
        let archive = self.archive.take();
        let query = self.search.clone();
        let scope = self.scope;
        let chosen = self.account.clone();
        let selected = self.project;
        let projects = project_folders(self.workspace_model.as_ref(ctx));
        ctx.spawn(
            async move {
                let mut archive = archive.unwrap_or_else(|| Archive::load(folder.join("busca")));
                let accounts = find_accounts(&claude);
                let error = read_each(&accounts, |claude| archive.refresh(claude));
                let is_wanted = |folder: &Path| match scope {
                    Scope::Project => {
                        selected.is_some()
                            && owner(folder, &projects).map(|project| project.id) == selected
                    }
                    Scope::All => true,
                };
                let results = Results::join(
                    accounts
                        .iter()
                        .map(|account| &account.claude)
                        .filter(|claude| chosen.as_ref().is_none_or(|chosen| chosen == *claude))
                        .map(|claude| archive.search(claude, &query, MAXIMUM_RESULTS, is_wanted)),
                    MAXIMUM_RESULTS,
                );
                (archive, accounts, results, error)
            },
            |me, (archive, accounts, results, error), ctx| {
                me.searching = false;
                me.accounts = accounts;
                me.archive = Some(archive);
                me.results = Some(results);
                me.error = error;
                if me.outdated {
                    me.refresh(ctx);
                }
                ctx.notify();
            },
        );
    }
}

impl Entity for ArchivePanel {
    type Event = ();
}

impl View for ArchivePanel {
    fn ui_name() -> &'static str {
        "ArchivePanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for ArchivePanel {
    type Action = ArchiveAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ArchiveAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceArchive)
            }
            ArchiveAction::SetScope(scope) => {
                if self.scope != *scope {
                    self.scope = *scope;
                    self.search_again(ctx);
                }
            }
            ArchiveAction::SetAccount(account) => {
                if self.account != *account {
                    self.account = account.clone();
                    self.search_again(ctx);
                }
            }
            ArchiveAction::Reopen {
                claude,
                session,
                folder,
            } => ctx.dispatch_typed_action_deferred(WorkspaceAction::ReopenClaudeConversation {
                claude: claude.clone(),
                session: session.clone(),
                folder: folder.clone(),
            }),
        }
    }
}
