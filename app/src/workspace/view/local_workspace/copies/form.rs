use std::path::{Path, PathBuf};

use kikito_copies::{IgnoredFile, Plan, Start};
use kikito_environments::install_command;
use warpui::{SingletonEntity as _, ViewContext, ViewHandle};

use super::{CopiesPanel, open_terminal};
use crate::appearance::Appearance;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::tab_configs::tab_config::generated_worktree_path;

/// The answers for a new copy.
pub(super) struct Form {
    main: PathBuf,
    pub(super) branch: String,
    /// Where the copy goes, once the branch has a name.
    pub(super) folder: Option<PathBuf>,
    pub(super) starts: Vec<Start>,
    pub(super) start: usize,
    /// Here `needed` is what the user chose.
    pub(super) files: Vec<IgnoredFile>,
    pub(super) install: Option<String>,
    pub(super) installs: bool,
    pub(super) opens_claude: bool,
}

impl Form {
    fn new(plan: Plan, install: Option<String>) -> Self {
        Self {
            main: plan.main,
            branch: String::new(),
            folder: None,
            starts: plan.starts,
            start: 0,
            files: plan.files,
            installs: install.is_some(),
            install,
            opens_claude: true,
        }
    }

    fn set_branch(&mut self, branch: &str) {
        self.branch = branch.trim().to_owned();
        self.folder = folder_name(&self.branch)
            .map(|name| free_folder(&generated_worktree_path(&self.main, &name)));
    }

    fn commands(&self) -> Vec<String> {
        self.install
            .iter()
            .filter(|_| self.installs)
            .cloned()
            .chain(self.opens_claude.then(|| "claude".to_owned()))
            .collect()
    }
}

impl CopiesPanel {
    pub(super) fn text_input(
        placeholder: &str,
        ctx: &mut ViewContext<Self>,
    ) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let appearance = Appearance::as_ref(ctx);
            EditorView::single_line(
                SingleLineEditorOptions {
                    text: TextOptions::ui_text(Some(12.), appearance),
                    ..Default::default()
                },
                ctx,
            )
        });
        editor.update(ctx, |editor, ctx| {
            editor.set_placeholder_text(placeholder, ctx)
        });
        editor
    }

    pub(super) fn branch_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = Self::text_input("exporta-csv", ctx);
        ctx.subscribe_to_view(&editor, |me, editor_view, event, ctx| match event {
            EditorEvent::Edited(_) => {
                let text = editor_view.as_ref(ctx).buffer_text(ctx);
                if let Some(form) = &mut me.form {
                    form.set_branch(&text);
                }
                ctx.notify();
            }
            EditorEvent::Enter => {
                me.create(ctx);
                ctx.notify();
            }
            EditorEvent::Escape => {
                me.close_form();
                ctx.notify();
            }
            EditorEvent::Focused | EditorEvent::Blurred => ctx.notify(),
            _ => {}
        });
        editor
    }

    pub(super) fn open_form(&mut self, ctx: &mut ViewContext<Self>) {
        self.run(
            ctx,
            |project| {
                let plan = kikito_copies::plan(project)?;
                let install = install_command(&plan.main);
                Ok((plan, install))
            },
            |me, (plan, install), ctx| {
                if plan.starts.is_empty() {
                    me.error = Some(
                        "Este projeto ainda não tem uma branch com commits para copiar.".to_owned(),
                    );
                    return;
                }
                me.form = Some(Form::new(plan, install));
                me.branch_input.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo("", ctx)
                });
                ctx.focus(&me.branch_input);
            },
        );
    }

    pub(super) fn close_form(&mut self) {
        self.form = None;
        self.error = None;
    }

    pub(super) fn create(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(form) = &self.form else {
            return;
        };
        let (Some(folder), Some(start)) =
            (form.folder.clone(), form.starts.get(form.start).cloned())
        else {
            self.error = Some("Dê um nome para a branch.".to_owned());
            return;
        };
        let main = form.main.clone();
        let branch = form.branch.clone();
        let files: Vec<String> = form
            .files
            .iter()
            .filter(|file| file.needed)
            .map(|file| file.path.clone())
            .collect();
        let commands = form.commands();
        let installs = form.install.is_some() && form.installs;
        self.run(
            ctx,
            move |project| {
                kikito_copies::create(project, &branch, &start, &folder)?;
                // The copy exists now, so a failure here must not look like it does not.
                let failed = kikito_copies::bring(&main, &folder, &files).unwrap_or(files);
                Ok((folder, failed))
            },
            move |me, (folder, failed), ctx| {
                me.form = None;
                me.notice = Some(format!("Cópia criada em {}.", folder.display()));
                me.error = not_brought(&failed);
                if installs {
                    me.installing.insert(folder.clone());
                }
                open_terminal(folder, commands, ctx);
            },
        );
    }

    /// Brings what a copy lacks and installs its packages in a terminal.
    pub(super) fn prepare(&mut self, folder: PathBuf, ctx: &mut ViewContext<Self>) {
        let Some(overview) = &self.overview else {
            return;
        };
        let Some(main) = overview.copies.first().map(|copy| copy.folder.clone()) else {
            return;
        };
        let files = overview
            .copies
            .iter()
            .find(|copy| copy.folder == folder)
            .map(|copy| copy.lacking.clone())
            .unwrap_or_default();
        let install = self
            .installs
            .get(&folder)
            .filter(|_| !self.installing.contains(&folder))
            .cloned();
        self.run(
            ctx,
            move |_| {
                let failed = kikito_copies::bring(&main, &folder, &files)?;
                Ok((folder, failed))
            },
            move |me, (folder, failed), ctx| {
                me.error = not_brought(&failed);
                if let Some(install) = install {
                    me.notice =
                        Some("As dependências estão sendo instaladas no terminal.".to_owned());
                    me.installing.insert(folder.clone());
                    open_terminal(folder, vec![install], ctx);
                } else if failed.is_empty() {
                    me.notice = Some("Cópia pronta para usar.".to_owned());
                }
            },
        );
    }
}

fn not_brought(files: &[String]) -> Option<String> {
    (!files.is_empty()).then(|| {
        format!(
            "Não consegui trazer da pasta principal: {}.",
            files.join(", ")
        )
    })
}

/// A branch may have `/` and other characters that a folder cannot.
pub(super) fn folder_name(branch: &str) -> Option<String> {
    let name: String = branch
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            character => character,
        })
        .collect();
    let name = name.trim_matches(['.', ' ', '-']);
    (!name.is_empty()).then(|| name.to_owned())
}

fn free_folder(folder: &Path) -> PathBuf {
    if !folder.exists() {
        return folder.to_path_buf();
    }
    (2..)
        .map(|number| {
            let mut name = folder.as_os_str().to_owned();
            name.push(format!("-{number}"));
            PathBuf::from(name)
        })
        .find(|folder| !folder.exists())
        .unwrap_or_else(|| folder.to_path_buf())
}

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
