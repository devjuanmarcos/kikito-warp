use warpui::{AppContext, ModelHandle, ViewContext, ViewHandle};

use super::{
    DetachType, PaneConfiguration, PaneContent, PaneGroup, PaneId, PaneView, ShareableLink,
    ShareableLinkError,
};
use crate::app_state::LeafContents;
use crate::browser::view::BrowserView;
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::workspace::PaneViewLocator;

pub(crate) struct BrowserPane {
    view: ViewHandle<PaneView<BrowserView>>,
    configuration: ModelHandle<PaneConfiguration>,
}

impl BrowserPane {
    pub(crate) fn from_view(browser: ViewHandle<BrowserView>, ctx: &mut AppContext) -> Self {
        let configuration = browser.as_ref(ctx).configuration();
        let view = ctx.add_typed_action_view(browser.window_id(ctx), |ctx| {
            let id = PaneId::from_browser_pane_ctx(ctx);
            PaneView::new(id, browser, (), configuration.clone(), ctx)
        });
        Self {
            view,
            configuration,
        }
    }

    pub(crate) fn browser(&self, ctx: &AppContext) -> ViewHandle<BrowserView> {
        self.view.as_ref(ctx).child(ctx)
    }
}

impl PaneContent for BrowserPane {
    fn id(&self) -> PaneId {
        PaneId::from_browser_pane_view(&self.view)
    }

    /// A native page lives in one window and one surface, so a project gets a single presenter.
    /// Undo-close and tab reattachment must not bring back a second one.
    fn pre_attach(&self, _: &PaneGroup, ctx: &mut ViewContext<PaneGroup>) -> bool {
        !self.browser(ctx).as_ref(ctx).other_presenter_attached(ctx)
    }

    fn attach(
        &self,
        group: &PaneGroup,
        focus_handle: PaneFocusHandle,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        self.view
            .update(ctx, |view, ctx| view.set_focus_handle(focus_handle, ctx));
        let browser = self.browser(ctx);
        let pane_id = self.id();
        ctx.subscribe_to_view(&browser, move |group, _, event, ctx| {
            group.handle_pane_event(pane_id, event, ctx)
        });
        ctx.subscribe_to_view(&self.view, move |group, _, event, ctx| {
            group.handle_pane_view_event(pane_id, event, ctx)
        });
        // Panes kept for undo-close are reattached with their group but stay invisible.
        let locator = (!group.is_pane_hidden_for_close(pane_id)).then(|| PaneViewLocator {
            pane_group_id: ctx.view_id(),
            pane_id,
        });
        browser.update(ctx, |view, ctx| view.set_attached(locator, ctx));
    }

    fn detach(&self, _: &PaneGroup, detach_type: DetachType, ctx: &mut ViewContext<PaneGroup>) {
        let browser = self.browser(ctx);
        // The native surface is not part of the WarpUI tree, so it must be hidden explicitly.
        browser.update(ctx, |view, ctx| {
            view.set_attached(None, ctx);
            match detach_type {
                DetachType::Closed => view.release_pages(ctx),
                DetachType::HiddenForClose | DetachType::Moved => {}
            }
        });
        ctx.unsubscribe_to_view(&browser);
        ctx.unsubscribe_to_view(&self.view);
    }

    fn snapshot(&self, _: &AppContext) -> LeafContents {
        LeafContents::Browser
    }

    fn focus(&self, ctx: &mut ViewContext<PaneGroup>) {
        self.browser(ctx).update(ctx, |view, ctx| view.focus(ctx));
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
