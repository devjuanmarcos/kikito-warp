use std::path::{Path, PathBuf};

use kikito_copies::{Comparison, Joined, compare};
use warpui::{ViewContext, ViewHandle};

use super::CopiesPanel;
use crate::editor::{EditorView, Event as EditorEvent};
use crate::workspace::action::WorkspaceAction;

impl CopiesPanel {
    pub(super) fn message_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = Self::text_input("Mensagem do commit", ctx);
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Enter => {
                me.commit(ctx);
                ctx.notify();
            }
            EditorEvent::Focused | EditorEvent::Blurred => ctx.notify(),
            _ => {}
        });
        editor
    }

    pub(super) fn compare(&mut self, folder: PathBuf, ctx: &mut ViewContext<Self>) {
        self.run(
            ctx,
            move |project| compare(project, &folder),
            |me, comparison, _| me.comparison = Some(comparison),
        );
    }

    pub(super) fn compare_again(&mut self, ctx: &mut ViewContext<Self>) {
        if let Some(comparison) = &self.comparison {
            self.compare(comparison.folder.clone(), ctx);
        }
    }

    /// Runs `work` on the open comparison and compares again, with `notice` above the result.
    fn change_copy(
        &mut self,
        ctx: &mut ViewContext<Self>,
        notice: &'static str,
        work: impl FnOnce(&Path, &Comparison) -> anyhow::Result<()> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut ViewContext<Self>) + Send + 'static,
    ) {
        let Some(comparison) = self.comparison.clone() else {
            return;
        };
        self.run(
            ctx,
            move |project| {
                work(project, &comparison)?;
                compare(project, &comparison.folder)
            },
            move |me, comparison, ctx| {
                me.comparison = Some(comparison);
                me.notice = Some(notice.to_owned());
                done(me, ctx);
            },
        );
    }

    pub(super) fn commit(&mut self, ctx: &mut ViewContext<Self>) {
        let message = self.message_input.as_ref(ctx).buffer_text(ctx);
        let message = message.trim().to_owned();
        if message.is_empty() {
            self.error = Some("Escreva a mensagem do commit.".to_owned());
            return;
        }
        self.change_copy(
            ctx,
            "Commit feito na cópia.",
            move |project, comparison| {
                kikito_copies::commit_all(project, &comparison.folder, &message)
            },
            |me, ctx| {
                me.message_input.update(ctx, |editor, ctx| {
                    editor.set_buffer_text_ignoring_undo("", ctx)
                });
            },
        );
    }

    pub(super) fn bring_target(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(comparison) = self.comparison.clone() else {
            return;
        };
        self.run(
            ctx,
            move |project| {
                let conflicts = kikito_copies::bring_target(project, &comparison)?;
                Ok((conflicts, compare(project, &comparison.folder)?))
            },
            |me, (conflicts, comparison), _| {
                if conflicts.is_empty() {
                    me.notice = Some("A cópia já tem o que a principal tinha de novo.".to_owned());
                }
                me.comparison = Some(comparison);
            },
        );
    }

    pub(super) fn finish_merge(&mut self, ctx: &mut ViewContext<Self>) {
        self.change_copy(
            ctx,
            "Conflito resolvido. A cópia já pode ser juntada.",
            |project, comparison| kikito_copies::commit_all(project, &comparison.folder, ""),
            |_, _| {},
        );
    }

    pub(super) fn abort_merge(&mut self, ctx: &mut ViewContext<Self>) {
        self.change_copy(
            ctx,
            "A cópia voltou ao último commit dela.",
            |project, comparison| kikito_copies::abort_target(project, &comparison.folder),
            |_, _| {},
        );
    }

    pub(super) fn join(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(comparison) = self.comparison.clone() else {
            return;
        };
        self.run(
            ctx,
            move |project| kikito_copies::join(project, &comparison),
            |me, joined, _| {
                me.comparison = None;
                me.notice = Some(format!(
                    "Cópia juntada em {}. Se não precisar mais dela, limpe a cópia.",
                    joined.target
                ));
                me.joined = Some(joined);
            },
        );
    }

    pub(super) fn undo_join(&mut self, joined: Joined, ctx: &mut ViewContext<Self>) {
        self.run(
            ctx,
            move |project| {
                kikito_copies::undo_join(project, &joined)?;
                Ok(joined.target)
            },
            |me, target, _| {
                me.notice = Some(format!(
                    "Junção desfeita. {target} voltou a ser como antes."
                ));
            },
        );
    }

    pub(super) fn open_changes(&self, path: &str, ctx: &mut ViewContext<Self>) {
        if let Some(comparison) = &self.comparison {
            ctx.dispatch_typed_action_deferred(WorkspaceAction::OpenLocalGitRevisions {
                repository: comparison.folder.clone(),
                path: path.to_owned(),
                before: comparison.base.clone(),
                after: comparison.snapshot.clone(),
            });
        }
    }
}
