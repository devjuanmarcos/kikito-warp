use std::path::PathBuf;

use warp_editor::content::buffer::InitialBufferState;
use warp_editor::render::element::VerticalExpansionBehavior;
use warpui::r#async::SpawnedFutureHandle;
use warpui::elements::{ChildView, Container, Element, MouseStateHandle, Text};
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::UiComponent;
use warpui::{
    AppContext, Entity, ModelHandle, SingletonEntity, TypedActionView, View, ViewContext,
    ViewHandle,
};

use super::editor::NavBarBehavior;
use super::editor::scroll::{ScrollPosition, ScrollTrigger};
use super::editor::view::{CodeEditorEvent, CodeEditorRenderOptions, CodeEditorView};
use super::editor_management::CodeSource;
use crate::appearance::Appearance;
use crate::editor::InteractionState;
use crate::local_git::{GitDiffComparison, GitDiffContents};
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::pane_group::pane::view::{
    HeaderContent, HeaderRenderContext, StandardHeader, StandardHeaderOptions,
};
use crate::pane_group::{BackingView, PaneConfiguration, PaneEvent, PaneHeaderAction};
use crate::ui_components::buttons::icon_button_with_color;
use crate::ui_components::{blended_colors, icons};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum GitDiffAction {
    Refresh,
}

pub(crate) struct GitDiffView {
    repository: PathBuf,
    path: PathBuf,
    comparison: GitDiffComparison,
    title: String,
    editor: ViewHandle<CodeEditorView>,
    configuration: ModelHandle<PaneConfiguration>,
    refresh_mouse: MouseStateHandle,
    task: Option<SpawnedFutureHandle>,
    generation: u64,
    loading: bool,
    error: Option<String>,
    binary: bool,
}

impl GitDiffView {
    pub(crate) fn new(
        repository: PathBuf,
        path: PathBuf,
        comparison: GitDiffComparison,
        title: String,
        ctx: &mut ViewContext<Self>,
    ) -> Self {
        let configuration = ctx.add_model(|ctx| {
            let mut configuration = PaneConfiguration::new("");
            configuration.set_title(&title, ctx);
            configuration
        });
        let editor = ctx.add_typed_action_view(|ctx| {
            let mut editor = CodeEditorView::new(
                None,
                None,
                CodeEditorRenderOptions::new(VerticalExpansionBehavior::FillMaxHeight),
                ctx,
            );
            editor.set_interaction_state(InteractionState::Selectable, ctx);
            editor.set_show_nav_bar(false);
            editor.set_nav_bar_behavior(NavBarBehavior::NotClosable, ctx);
            editor.set_language_with_local_path(&repository.join(&path), ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |_, _, event, ctx| {
            if matches!(event, CodeEditorEvent::Focused) {
                ctx.emit(PaneEvent::FocusSelf);
            }
        });
        let mut view = Self {
            repository,
            path,
            comparison,
            title,
            editor,
            configuration,
            refresh_mouse: MouseStateHandle::default(),
            task: None,
            generation: 0,
            loading: true,
            error: None,
            binary: false,
        };
        view.refresh(ctx);
        view
    }

    pub(crate) fn source(&self) -> CodeSource {
        CodeSource::GitDiff {
            repository: self.repository.clone(),
            path: self.path.clone(),
            comparison: self.comparison.clone(),
        }
    }

    pub(crate) fn configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.configuration.clone()
    }

    pub(crate) fn refresh(&mut self, ctx: &mut ViewContext<Self>) {
        if ctx.is_self_or_child_focused() {
            ctx.focus_self();
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let (repository, path, comparison) = (
            self.repository.clone(),
            self.path.clone(),
            self.comparison.clone(),
        );
        self.loading = true;
        self.error = None;
        self.task =
            Some(ctx.spawn(
                async move {
                    crate::local_git::read_diff_contents(&repository, &path, &comparison).await
                },
                move |view, result, ctx| {
                    if view.generation != generation {
                        return;
                    }
                    view.task = None;
                    view.loading = false;
                    match result {
                        Ok(contents) => view.apply_contents(contents, ctx),
                        Err(error) => view.error = Some(error.to_string()),
                    }
                    if ctx.is_self_focused() {
                        view.focus(ctx);
                    }
                    ctx.notify();
                },
            ));
        ctx.notify();
    }

    fn apply_contents(&mut self, contents: GitDiffContents, ctx: &mut ViewContext<Self>) {
        self.binary = contents.binary;
        if self.binary {
            return;
        }
        let before = contents
            .before
            .as_ref()
            .and_then(|file| file.text())
            .unwrap_or_default();
        let after = contents
            .after
            .as_ref()
            .and_then(|file| file.text())
            .unwrap_or_default();
        self.editor.update(ctx, |editor, ctx| {
            editor.reset(InitialBufferState::plain_text(after), ctx);
            editor.set_base(before, true, ctx);
            editor.expand_diffs(ctx);
            let version = editor.buffer_version(ctx);
            editor.set_pending_scroll(ScrollTrigger::new(
                ScrollPosition::LineAndColumn(warp_util::path::LineAndColumnArg {
                    line_num: 1,
                    column_num: Some(0),
                }),
                version,
            ));
        });
    }

    pub(crate) fn focus(&self, ctx: &mut ViewContext<Self>) {
        if self.loading || self.error.is_some() || self.binary {
            ctx.focus_self();
        } else {
            ctx.focus(&self.editor);
        }
    }

    fn refresh_button(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        icon_button_with_color(
            appearance,
            icons::Icon::Refresh,
            false,
            self.refresh_mouse.clone(),
            blended_colors::text_sub(appearance.theme(), appearance.theme().background()).into(),
        )
        .build()
        .on_click(|ctx, _, _| {
            ctx.dispatch_typed_action::<PaneHeaderAction<GitDiffAction, GitDiffAction>>(
                PaneHeaderAction::CustomAction(GitDiffAction::Refresh),
            );
        })
        .finish()
    }
}

impl Entity for GitDiffView {
    type Event = PaneEvent;
}

impl Drop for GitDiffView {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

impl View for GitDiffView {
    fn ui_name() -> &'static str {
        "GitDiffView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let message = if self.loading {
            Some("Carregando comparação…")
        } else if let Some(error) = &self.error {
            Some(error.as_str())
        } else if self.binary {
            Some("Este arquivo é binário e não pode ser exibido como texto.")
        } else {
            None
        };
        if let Some(message) = message {
            let appearance = Appearance::as_ref(app);
            return Container::new(
                Text::new(message.to_owned(), appearance.ui_font_family(), 13.)
                    .with_color(
                        appearance
                            .theme()
                            .font_color(appearance.theme().background())
                            .into(),
                    )
                    .finish(),
            )
            .with_uniform_padding(16.)
            .finish();
        }
        ChildView::new(&self.editor).finish()
    }
}

impl TypedActionView for GitDiffView {
    type Action = GitDiffAction;
    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            GitDiffAction::Refresh => self.refresh(ctx),
        }
    }
}

impl BackingView for GitDiffView {
    type PaneHeaderOverflowMenuAction = GitDiffAction;
    type CustomAction = GitDiffAction;
    type AssociatedData = ();

    fn handle_pane_header_overflow_menu_action(
        &mut self,
        action: &GitDiffAction,
        ctx: &mut ViewContext<Self>,
    ) {
        self.handle_action(action, ctx);
    }
    fn handle_custom_action(&mut self, action: &GitDiffAction, ctx: &mut ViewContext<Self>) {
        self.handle_action(action, ctx);
    }
    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(PaneEvent::Close);
    }
    fn focus_contents(&mut self, ctx: &mut ViewContext<Self>) {
        self.focus(ctx);
    }
    fn set_focus_handle(&mut self, _: PaneFocusHandle, _: &mut ViewContext<Self>) {}
    fn render_header_content(
        &self,
        _: &HeaderRenderContext<'_>,
        app: &AppContext,
    ) -> HeaderContent {
        HeaderContent::Standard(StandardHeader {
            title: self.title.clone(),
            title_secondary: None,
            title_style: None,
            title_clip_config: ClipConfig::start(),
            title_max_width: None,
            left_of_title: None,
            right_of_title: None,
            left_of_overflow: Some(self.refresh_button(app)),
            options: StandardHeaderOptions {
                always_show_icons: true,
                ..Default::default()
            },
        })
    }
}
