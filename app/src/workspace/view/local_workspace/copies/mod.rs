//! The "Cópias do projeto" side panel: the git worktrees of the project, what each one still
//! holds, a cleanup that can be undone and new copies that are ready to use.

mod compare;
mod compare_render;
mod form;
mod render;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use form::Form;
use kikito_copies::{Comparison, Inspection, Joined, Overview, WorkingCopy};
use kikito_environments::{install_command, missing_install};
use warpui::elements::{
    ClippedScrollStateHandle, Element, MouseStateHandle, ResizableStateHandle,
    resizable_state_handle,
};
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use crate::appearance::Appearance;
use crate::editor::EditorView;
use crate::local_workspace::model::WorkspaceModel;
use crate::terminal::TerminalView;
use crate::workspace::action::WorkspaceAction;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CopiesAction {
    Close,
    Refresh,
    OpenTerminal(PathBuf),
    AskClean(PathBuf),
    Clean(PathBuf),
    Forget(PathBuf),
    Restore(String),
    AskDiscard(String),
    Discard(String),
    Cancel,
    /// Opens the form of a new copy.
    New,
    CloseForm,
    SetStart(usize),
    ToggleFile(usize),
    ToggleInstall,
    SetOpensClaude(bool),
    Create,
    Prepare(PathBuf),
    /// Opens the page that compares a copy with the main one.
    Compare(PathBuf),
    CloseComparison,
    OpenChanges(String),
    Commit,
    /// Merges the main copy into the copy, where conflicts are solved.
    BringTarget,
    FinishMerge,
    AbortMerge,
    Join,
    UndoJoin,
}

/// What waits for a second click.
enum Question {
    Clean {
        folder: PathBuf,
        inspection: Inspection,
    },
    Discard(String),
}

pub(crate) struct CopiesPanel {
    workspace_model: ModelHandle<WorkspaceModel>,
    visible: bool,
    folder: Option<PathBuf>,
    overview: Option<Overview>,
    /// The command that installs the packages of each copy that lacks them.
    installs: HashMap<PathBuf, String>,
    /// Copies where that command was sent to a terminal since the list was last refreshed.
    installing: HashSet<PathBuf>,
    form: Option<Form>,
    branch_input: ViewHandle<EditorView>,
    comparison: Option<Comparison>,
    message_input: ViewHandle<EditorView>,
    /// The last join, while it can be undone from here.
    joined: Option<Joined>,
    /// Folders where a terminal of Kikito is.
    terminals: Vec<PathBuf>,
    loading: bool,
    /// Something changed while the list was being read.
    outdated: bool,
    working: bool,
    /// Tells late answers about another project apart.
    generation: usize,
    question: Option<Question>,
    notice: Option<String>,
    error: Option<String>,
    width: ResizableStateHandle,
    scroll: ClippedScrollStateHandle,
    mouse_states: RefCell<HashMap<(&'static str, String), MouseStateHandle>>,
}

impl CopiesPanel {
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
            overview: None,
            installs: HashMap::new(),
            installing: HashSet::new(),
            form: None,
            branch_input: Self::branch_input(ctx),
            comparison: None,
            message_input: Self::message_input(ctx),
            joined: None,
            terminals: Vec::new(),
            loading: false,
            outdated: false,
            working: false,
            generation: 0,
            question: None,
            notice: None,
            error: None,
            width: resizable_state_handle(400.),
            scroll: ClippedScrollStateHandle::default(),
            mouse_states: RefCell::new(HashMap::new()),
        }
    }

    pub(crate) fn set_visible(&mut self, visible: bool, ctx: &mut ViewContext<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.form = None;
        self.comparison = None;
        self.clear_messages();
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

    fn clear_messages(&mut self) {
        self.question = None;
        self.joined = None;
        self.notice = None;
        self.error = None;
    }

    fn on_workspace_changed(&mut self, ctx: &mut ViewContext<Self>) {
        let folder = selected_folder(self.workspace_model.as_ref(ctx));
        if self.folder == folder {
            return;
        }
        self.folder = folder;
        self.generation += 1;
        self.overview = None;
        self.installs.clear();
        self.installing.clear();
        self.form = None;
        self.comparison = None;
        self.loading = false;
        self.working = false;
        self.clear_messages();
        if self.visible {
            self.refresh(ctx);
        }
        ctx.notify();
    }

    fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        self.terminals = terminal_folders(ctx);
        if self.loading {
            self.outdated = true;
            return;
        }
        let Some(folder) = self.folder.clone() else {
            return;
        };
        self.loading = true;
        self.outdated = false;
        let generation = self.generation;
        ctx.spawn(
            async move {
                let overview = kikito_copies::read(&folder)?;
                let installs = missing_installs(&overview.copies);
                anyhow::Ok((overview, installs))
            },
            move |me, overview, ctx| {
                if me.generation != generation {
                    return;
                }
                me.loading = false;
                match overview {
                    Ok((overview, installs)) => {
                        me.overview = Some(overview);
                        me.installs = installs;
                    }
                    Err(error) => me.error = Some(format!("{error:#}")),
                }
                if me.outdated {
                    me.refresh(ctx);
                }
                ctx.notify();
            },
        );
    }

    /// Runs `work` on the project in the background, then `done` with what it returned.
    fn run<T: Send + 'static>(
        &mut self,
        ctx: &mut ViewContext<Self>,
        work: impl FnOnce(&Path) -> anyhow::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut ViewContext<Self>) + Send + 'static,
    ) {
        let Some(project) = self.folder.clone().filter(|_| !self.working) else {
            return;
        };
        self.clear_messages();
        self.working = true;
        let generation = self.generation;
        ctx.spawn(async move { work(&project) }, move |me, result, ctx| {
            if me.generation != generation {
                return;
            }
            me.working = false;
            match result {
                Ok(value) => done(me, value, ctx),
                Err(error) => me.error = Some(format!("{error:#}")),
            }
            me.refresh(ctx);
            ctx.notify();
        });
    }

    fn has_terminal(&self, folder: &Path) -> bool {
        self.terminals
            .iter()
            .any(|terminal| kikito_copies::is_inside(terminal, folder))
    }

    fn ask_clean(&mut self, folder: PathBuf, ctx: &mut ViewContext<Self>) {
        let copy = folder.clone();
        self.run(
            ctx,
            move |project| kikito_copies::inspect(project, &copy),
            |me, inspection, _| me.question = Some(Question::Clean { folder, inspection }),
        );
    }

    fn clean(&mut self, folder: PathBuf, ctx: &mut ViewContext<Self>) {
        // Shells such as PowerShell do not tell the system in which folder they are.
        self.terminals = terminal_folders(ctx);
        if self.has_terminal(&folder) {
            self.clear_messages();
            self.error =
                Some("Há um terminal do Kikito nesta cópia. Feche-o antes de limpar.".to_owned());
            return;
        }
        self.run(
            ctx,
            move |project| kikito_copies::clean(project, &folder),
            |me, cleaned, _| {
                let mut notice = if cleaned.saved {
                    "Cópia limpa. O que não estava em nenhum commit ficou guardado abaixo, e a \
                     branch continua no projeto."
                } else {
                    "Cópia limpa. Não havia nada para guardar, e a branch continua no projeto."
                }
                .to_owned();
                if let Some(leftover) = cleaned.leftover {
                    notice.push_str(&format!(
                        " Sobraram arquivos que o sistema não deixou apagar em {}.",
                        leftover.display()
                    ));
                }
                me.notice = Some(notice);
            },
        );
    }

    fn restore(&mut self, id: String, ctx: &mut ViewContext<Self>) {
        self.run(
            ctx,
            move |project| kikito_copies::restore(project, &id),
            |me, restored, _| {
                let place = restored.folder.display();
                me.notice = Some(if restored.detached {
                    format!(
                        "Cópia de volta em {place}, fora da branch: ela avançou ou está aberta em \
                         outra cópia."
                    )
                } else {
                    format!("Cópia de volta em {place}.")
                });
            },
        );
    }
}

/// A project that is used without its packages does not need them in the copies either.
fn missing_installs(copies: &[WorkingCopy]) -> HashMap<PathBuf, String> {
    let Some((main, others)) = copies.split_first() else {
        return HashMap::new();
    };
    if install_command(&main.folder).is_none() || missing_install(&main.folder).is_some() {
        return HashMap::new();
    }
    others
        .iter()
        .filter_map(|copy| Some((copy.folder.clone(), missing_install(&copy.folder)?)))
        .collect()
}

fn selected_folder(model: &WorkspaceModel) -> Option<PathBuf> {
    let project = model.project(model.selected_project()?)?;
    Some(PathBuf::from(&project.path))
}

fn open_terminal(folder: PathBuf, commands: Vec<String>, ctx: &mut ViewContext<CopiesPanel>) {
    ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalTerminalInFolder {
        folder,
        commands,
    });
}

fn terminal_folders(ctx: &AppContext) -> Vec<PathBuf> {
    ctx.window_ids()
        .filter_map(|window| ctx.views_of_type::<TerminalView>(window))
        .flatten()
        .filter_map(|terminal| terminal.as_ref(ctx).pwd_if_local(ctx))
        .map(PathBuf::from)
        .collect()
}

impl Entity for CopiesPanel {
    type Event = ();
}

impl View for CopiesPanel {
    fn ui_name() -> &'static str {
        "CopiesPanel"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        render::render(self, Appearance::as_ref(app), app)
    }
}

impl TypedActionView for CopiesPanel {
    type Action = CopiesAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            CopiesAction::Close => {
                ctx.dispatch_typed_action_deferred(WorkspaceAction::ToggleLocalWorkspaceCopies)
            }
            CopiesAction::Refresh => {
                self.clear_messages();
                self.installing.clear();
                self.compare_again(ctx);
                self.refresh(ctx);
            }
            CopiesAction::OpenTerminal(folder) => open_terminal(folder.clone(), Vec::new(), ctx),
            CopiesAction::AskClean(folder) => self.ask_clean(folder.clone(), ctx),
            CopiesAction::Clean(folder) => self.clean(folder.clone(), ctx),
            CopiesAction::Forget(folder) => {
                let folder = folder.clone();
                self.run(
                    ctx,
                    move |project| kikito_copies::forget(project, &folder),
                    |me, (), _| {
                        me.notice = Some("Cópia fora da lista. A branch continua.".to_owned())
                    },
                );
            }
            CopiesAction::Restore(id) => self.restore(id.clone(), ctx),
            CopiesAction::AskDiscard(id) => {
                self.clear_messages();
                self.question = Some(Question::Discard(id.clone()));
            }
            CopiesAction::Discard(id) => {
                let id = id.clone();
                self.run(
                    ctx,
                    move |project| kikito_copies::discard(project, &id),
                    |me, (), _| me.notice = Some("Cópia guardada apagada.".to_owned()),
                );
            }
            CopiesAction::Cancel => self.question = None,
            CopiesAction::New => self.open_form(ctx),
            CopiesAction::CloseForm => self.close_form(),
            CopiesAction::SetStart(index) => {
                if let Some(form) = &mut self.form {
                    form.start = *index;
                }
            }
            CopiesAction::ToggleFile(index) => {
                if let Some(file) = self
                    .form
                    .as_mut()
                    .and_then(|form| form.files.get_mut(*index))
                {
                    file.needed = !file.needed;
                }
            }
            CopiesAction::ToggleInstall => {
                if let Some(form) = &mut self.form {
                    form.installs = !form.installs;
                }
            }
            CopiesAction::SetOpensClaude(opens) => {
                if let Some(form) = &mut self.form {
                    form.opens_claude = *opens;
                }
            }
            CopiesAction::Create => self.create(ctx),
            CopiesAction::Prepare(folder) => self.prepare(folder.clone(), ctx),
            CopiesAction::Compare(folder) => self.compare(folder.clone(), ctx),
            CopiesAction::CloseComparison => {
                self.clear_messages();
                self.comparison = None;
            }
            CopiesAction::OpenChanges(path) => self.open_changes(path, ctx),
            CopiesAction::Commit => self.commit(ctx),
            CopiesAction::BringTarget => self.bring_target(ctx),
            CopiesAction::FinishMerge => self.finish_merge(ctx),
            CopiesAction::AbortMerge => self.abort_merge(ctx),
            CopiesAction::Join => self.join(ctx),
            CopiesAction::UndoJoin => {
                if let Some(joined) = self.joined.clone() {
                    self.undo_join(joined, ctx);
                }
            }
        }
        ctx.notify();
    }
}
