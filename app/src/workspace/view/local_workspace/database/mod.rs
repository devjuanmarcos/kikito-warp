//! The "Banco de dados" side panel: the databases found in the project's `.env` files, their
//! tables and queries that only read.

mod render;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use kikito_database::{
    Approval, Connection, DEFAULT_ROWS, Failure, Grid, Table, approval, approve, detect, forget,
    preview_sql, query, tables,
};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::appearance::Appearance;
use crate::editor::{
    EditorOptions, EditorView, EnterAction, EnterSettings, Event as EditorEvent,
    SingleLineEditorOptions, TextOptions,
};
use crate::local_workspace::model::WorkspaceModel;
use crate::workspace::action::WorkspaceAction;

const PANEL_WIDTH: f32 = 540.;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DatabaseAction {
    Close,
    Refresh,
    /// Shows what using this connection means, before the first use.
    Ask(String),
    Cancel,
    /// Whether agents may use the connection being confirmed.
    SetAgents(bool),
    Approve,
    Forget(String),
    Open(String),
    Back,
    /// Changes what agents may do with the open connection.
    AllowAgents(bool),
    Preview {
        schema: String,
        table: String,
    },
    Run,
    Copy,
}

struct Found {
    connection: Connection,
    approval: Option<Approval>,
}

struct Question {
    id: String,
    agents: bool,
}

struct OpenDatabase {
    connection: Connection,
    agents: bool,
    /// `None` while they are being read.
    tables: Option<Result<Vec<Table>, Failure>>,
    result: Option<Result<Grid, Failure>>,
    running: bool,
}

pub(crate) struct DatabasePanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    folder: Option<PathBuf>,
    /// `None` until the project was read.
    found: Option<Vec<Found>>,
    question: Option<Question>,
    open: Option<OpenDatabase>,
    filter_input: ViewHandle<EditorView>,
    sql_input: ViewHandle<EditorView>,
    /// Tells late answers about another project or connection apart.
    generation: usize,
    error: Option<String>,
    width: ResizableStateHandle,
    list_scroll: ClippedScrollStateHandle,
    tables_scroll: ClippedScrollStateHandle,
    sql_scroll: ClippedScrollStateHandle,
    grid_scroll: (ClippedScrollStateHandle, ClippedScrollStateHandle),
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl DatabasePanel {
    pub(crate) fn new(
        workspace_model: ModelHandle<WorkspaceModel>,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        ctx.observe(&workspace_model, |me, _, ctx| me.on_workspace_changed(ctx));
        let folder = selected_folder(workspace_model.as_ref(ctx));
        Self {
            workspace_model,
            visible: false,
            folder,
            found: None,
            question: None,
            open: None,
            filter_input: Self::filter_input(ctx),
            sql_input: Self::sql_input(ctx),
            generation: 0,
            error: None,
            width: resizable_state_handle(PANEL_WIDTH),
            list_scroll: ClippedScrollStateHandle::default(),
            tables_scroll: ClippedScrollStateHandle::default(),
            sql_scroll: ClippedScrollStateHandle::default(),
            grid_scroll: Default::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    fn filter_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let options = SingleLineEditorOptions {
                text: TextOptions::ui_text(Some(12.), appearance),
                ..Default::default()
            };
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("Filtrar tabelas", ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |_, _, event, ctx| {
            if matches!(
                event,
                EditorEvent::Edited(_) | EditorEvent::Focused | EditorEvent::Blurred
            ) {
                ctx.notify();
            }
        });
        editor
    }

    fn sql_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            let options = EditorOptions {
                text: TextOptions {
                    font_size_override: Some(12.),
                    font_family_override: Some(appearance.monospace_font_family()),
                    ..Default::default()
                },
                soft_wrap: true,
                autogrow: true,
                single_line: false,
                enter_settings: EnterSettings {
                    enter: EnterAction::InsertNewLineIfMultiLine,
                    ctrl_enter: EnterAction::Emit,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut editor = EditorView::new(options, ctx);
            editor.set_placeholder_text("SELECT * FROM pedidos LIMIT 100", ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::CtrlEnter | EditorEvent::CmdEnter => me.run(ctx),
            EditorEvent::Edited(_) | EditorEvent::Focused | EditorEvent::Blurred => ctx.notify(),
            _ => {}
        });
        editor
    }

    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.question = None;
        self.error = None;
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

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let folder = selected_folder(self.workspace_model.as_ref(ctx));
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        self.found = None;
        self.question = None;
        self.close_database(ctx);
        if self.visible {
            self.refresh(ctx);
        }
        ctx.notify();
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        if self.open.is_some() {
            self.read_tables(ctx);
        } else {
            self.find(ctx);
        }
    }

    fn find(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(project) = self.folder.clone() else {
            return;
        };
        let generation = self.generation;
        ctx.spawn(async move { find_in(&project) }, move |me, found, ctx| {
            if me.generation == generation {
                me.found = Some(found);
                ctx.notify();
            }
        });
    }

    fn connection(&self, id: &str) -> Option<&Found> {
        self.found
            .iter()
            .flatten()
            .find(|found| found.connection.id() == id)
    }

    fn ask(&mut self, id: String) {
        self.question = self.connection(&id).map(|found| Question {
            agents: !found.connection.may_be_production(),
            id,
        });
    }

    fn approve_question(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(question) = self.question.take() else {
            return;
        };
        let agents = question.agents;
        if self.save_approval(&question.id, Some(Approval { agents })) {
            self.open_database(&question.id, ctx);
        }
    }

    /// Writes the user's answer, or forgets it, and tells whether it was saved.
    fn save_approval(&mut self, id: &str, answer: Option<Approval>) -> bool {
        let Some(project) = self.folder.clone() else {
            return false;
        };
        let Some(found) = self
            .found
            .iter_mut()
            .flatten()
            .find(|found| found.connection.id() == id)
        else {
            return false;
        };
        let saved = match answer {
            Some(answer) => approve(&project, &found.connection, answer),
            None => forget(&project, &found.connection),
        };
        match saved {
            Ok(()) => {
                found.approval = answer;
                true
            }
            Err(error) => {
                self.error = Some(format!("{error:#}"));
                false
            }
        }
    }

    fn open_database(&mut self, id: &str, ctx: &mut ViewContext<Self>) {
        let Some((connection, approval)) = self
            .connection(id)
            .and_then(|found| Some((found.connection.clone(), found.approval?)))
        else {
            return;
        };
        self.close_database(ctx);
        self.open = Some(OpenDatabase {
            connection,
            agents: approval.agents,
            tables: None,
            result: None,
            running: false,
        });
        self.read_tables(ctx);
    }

    fn close_database(&mut self, ctx: &mut ViewContext<Self>) {
        self.generation += 1;
        self.open = None;
        self.error = None;
        for input in [&self.filter_input, &self.sql_input] {
            input.update(ctx, |editor, ctx| {
                editor.set_buffer_text_ignoring_undo("", ctx)
            });
        }
    }

    /// Runs `work` in the background on the open connection, read again from its file so that a
    /// changed address is never used without a new confirmation.
    fn with_database<T: Send + 'static>(
        &self,
        ctx: &mut ViewContext<Self>,
        work: impl FnOnce(&Connection) -> Result<T, Failure> + Send + 'static,
        done: impl FnOnce(&mut OpenDatabase, Result<T, Failure>) + Send + 'static,
    ) {
        let (Some(project), Some(open)) = (self.folder.clone(), &self.open) else {
            return;
        };
        let known = open.connection.clone();
        let generation = self.generation;
        ctx.spawn(
            async move { work(&current(&project, &known)?) },
            move |me, result, ctx| {
                if me.generation != generation {
                    return;
                }
                if let Some(open) = &mut me.open {
                    done(open, result);
                }
                ctx.notify();
            },
        );
    }

    fn read_tables(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(open) = &mut self.open {
            open.tables = None;
        }
        self.with_database(ctx, tables, |open, tables| open.tables = Some(tables));
    }

    fn run(&mut self, ctx: &mut ViewContext<Self>) {
        let sql = self.sql_input.as_ref(ctx).buffer_text(ctx);
        let Some(open) = self.open.as_mut().filter(|open| !open.running) else {
            return;
        };
        open.running = true;
        open.result = None;
        self.with_database(
            ctx,
            move |connection| query(connection, &sql, DEFAULT_ROWS),
            |open, result| {
                open.running = false;
                open.result = Some(result);
            },
        );
        ctx.notify();
    }

    fn preview(&mut self, schema: &str, table: &str, ctx: &mut ViewContext<Self>) {
        let Some(open) = self.open.as_ref().filter(|open| !open.running) else {
            return;
        };
        let sql = preview_sql(open.connection.engine, schema, table);
        self.sql_input
            .update(ctx, |editor, ctx| editor.set_buffer_text(&sql, ctx));
        self.run(ctx);
    }

    fn allow_agents(&mut self, agents: bool) {
        let Some(id) = self.open.as_ref().map(|open| open.connection.id()) else {
            return;
        };
        if self.save_approval(&id, Some(Approval { agents }))
            && let Some(open) = &mut self.open
        {
            open.agents = agents;
        }
    }
}

fn find_in(project: &Path) -> Vec<Found> {
    detect(project)
        .into_iter()
        .map(|connection| Found {
            approval: approval(project, &connection),
            connection,
        })
        .collect()
}

/// The same connection as its file has it now, with the password of this moment.
fn current(project: &Path, known: &Connection) -> Result<Connection, Failure> {
    detect(project)
        .into_iter()
        .find(|connection| connection.id() == known.id())
        .filter(|connection| approval(project, connection).is_some())
        .ok_or_else(|| {
            Failure::Refused(
                "O endereço mudou no arquivo ou deixou de ser confirmado. Volte às conexões e \
                 confirme de novo."
                    .to_owned(),
            )
        })
}

fn selected_folder(model: &WorkspaceModel) -> Option<PathBuf> {
    let project = model.project(model.selected_project()?)?;
    Some(PathBuf::from(&project.path))
}

impl Entity for DatabasePanel {
    type Event = ();
}

impl View for DatabasePanel {
    fn ui_name() -> &'static str {
        "DatabasePanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for DatabasePanel {
    type Action = DatabaseAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.error = None;
        match action {
            DatabaseAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceDatabase)
            }
            DatabaseAction::Refresh => self.refresh(ctx),
            DatabaseAction::Ask(id) => self.ask(id.clone()),
            DatabaseAction::Cancel => self.question = None,
            DatabaseAction::SetAgents(agents) => {
                if let Some(question) = &mut self.question {
                    question.agents = *agents;
                }
            }
            DatabaseAction::Approve => self.approve_question(ctx),
            DatabaseAction::Forget(id) => {
                self.save_approval(id, None);
            }
            DatabaseAction::Open(id) => self.open_database(id, ctx),
            DatabaseAction::Back => {
                self.close_database(ctx);
                self.find(ctx);
            }
            DatabaseAction::AllowAgents(agents) => self.allow_agents(*agents),
            DatabaseAction::Preview { schema, table } => self.preview(schema, table, ctx),
            DatabaseAction::Run => self.run(ctx),
            DatabaseAction::Copy => {
                if let Some(Ok(grid)) = self.open.as_ref().and_then(|open| open.result.as_ref()) {
                    let text = render::as_text(grid);
                    ctx.clipboard().write(ClipboardContent::plain_text(text));
                }
            }
        }
        ctx.notify();
    }
}
