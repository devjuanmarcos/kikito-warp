use warpui::{AppContext, ModelHandle, SingletonEntity, ViewContext, ViewHandle};

use super::{
    DetachType, PaneConfiguration, PaneContent, PaneGroup, PaneId, PaneView, ShareableLink,
    ShareableLinkError,
};
use crate::app_state::LeafContents;
use crate::code::editor_management::CodeManager;
use crate::code::git_diff_view::GitDiffView;

pub(crate) struct GitDiffPane {
    view: ViewHandle<PaneView<GitDiffView>>,
    configuration: ModelHandle<PaneConfiguration>,
}

impl GitDiffPane {
    pub(crate) fn from_view(diff: ViewHandle<GitDiffView>, ctx: &mut AppContext) -> Self {
        let configuration = diff.as_ref(ctx).configuration();
        let view = ctx.add_typed_action_view(diff.window_id(ctx), |ctx| {
            let id = PaneId::from_git_diff_pane_ctx(ctx);
            PaneView::new(id, diff, (), configuration.clone(), ctx)
        });
        Self {
            view,
            configuration,
        }
    }

    fn diff(&self, ctx: &AppContext) -> ViewHandle<GitDiffView> {
        self.view.as_ref(ctx).child(ctx)
    }
}

impl PaneContent for GitDiffPane {
    fn id(&self) -> PaneId {
        PaneId::from_git_diff_pane_view(&self.view)
    }

    fn attach(
        &self,
        _: &PaneGroup,
        focus_handle: crate::pane_group::focus_state::PaneFocusHandle,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        self.view
            .update(ctx, |view, ctx| view.set_focus_handle(focus_handle, ctx));
        let diff = self.diff(ctx);
        let pane_id = self.id();
        ctx.subscribe_to_view(&diff, move |group, _, event, ctx| {
            group.handle_pane_event(pane_id, event, ctx)
        });
        ctx.subscribe_to_view(&self.view, move |group, _, event, ctx| {
            group.handle_pane_view_event(pane_id, event, ctx)
        });
        let source = diff.as_ref(ctx).source();
        let group_id = ctx.view_id();
        let window_id = ctx.window_id();
        CodeManager::handle(ctx).update(ctx, |manager, _| {
            manager.register_pane(group_id, window_id, pane_id, source)
        });
    }

    fn detach(&self, _: &PaneGroup, detach_type: DetachType, ctx: &mut ViewContext<PaneGroup>) {
        let diff = self.diff(ctx);
        ctx.unsubscribe_to_view(&diff);
        ctx.unsubscribe_to_view(&self.view);
        if matches!(detach_type, DetachType::Closed | DetachType::HiddenForClose) {
            let source = diff.as_ref(ctx).source();
            CodeManager::handle(ctx).update(ctx, |manager, _| {
                manager.deregister_pane(&source, self.id())
            });
        }
    }

    fn snapshot(&self, _: &AppContext) -> LeafContents {
        LeafContents::GitDiff
    }
    fn focus(&self, ctx: &mut ViewContext<PaneGroup>) {
        self.diff(ctx).update(ctx, |view, ctx| view.focus(ctx));
    }
    fn has_application_focus(&self, ctx: &mut ViewContext<PaneGroup>) -> bool {
        self.view.is_self_or_child_focused(ctx)
    }
    fn shareable_link(
        &self,
        _: &mut ViewContext<PaneGroup>,
    ) -> Result<ShareableLink, ShareableLinkError> {
        Ok(ShareableLink::Base)
    }
    fn pane_configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.configuration.clone()
    }
    fn is_pane_being_dragged(&self, ctx: &AppContext) -> bool {
        self.view.as_ref(ctx).is_being_dragged()
    }
}
