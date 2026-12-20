use warpui::{AppContext, ModelHandle, ViewContext, ViewHandle};

use super::{
    DetachType, PaneConfiguration, PaneContent, PaneGroup, PaneId, PaneView, ShareableLink,
    ShareableLinkError,
};
use crate::api_client::ApiClientView;
use crate::app_state::LeafContents;
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::workspace::PaneViewLocator;

pub(crate) struct ApiClientPane {
    view: ViewHandle<PaneView<ApiClientView>>,
    configuration: ModelHandle<PaneConfiguration>,
}

impl ApiClientPane {
    pub(crate) fn from_view(client: ViewHandle<ApiClientView>, ctx: &mut AppContext) -> Self {
        let configuration = client.as_ref(ctx).configuration();
        let view = ctx.add_typed_action_view(client.window_id(ctx), |ctx| {
            let id = PaneId::from_api_client_pane_ctx(ctx);
            PaneView::new(id, client, (), configuration.clone(), ctx)
        });
        Self {
            view,
            configuration,
        }
    }

    fn client(&self, ctx: &AppContext) -> ViewHandle<ApiClientView> {
        self.view.as_ref(ctx).child(ctx)
    }
}

impl PaneContent for ApiClientPane {
    fn id(&self) -> PaneId {
        PaneId::from_api_client_pane_view(&self.view)
    }

    fn attach(
        &self,
        group: &PaneGroup,
        focus_handle: PaneFocusHandle,
        ctx: &mut ViewContext<PaneGroup>,
    ) {
        self.view
            .update(ctx, |view, ctx| view.set_focus_handle(focus_handle, ctx));
        let client = self.client(ctx);
        let pane_id = self.id();
        ctx.subscribe_to_view(&client, move |group, _, event, ctx| {
            group.handle_pane_event(pane_id, event, ctx)
        });
        ctx.subscribe_to_view(&self.view, move |group, _, event, ctx| {
            group.handle_pane_view_event(pane_id, event, ctx)
        });
        // Panes kept for undo-close stay attached but must not be reused as the project's client.
        let locator = (!group.is_pane_hidden_for_close(pane_id)).then(|| PaneViewLocator {
            pane_group_id: ctx.view_id(),
            pane_id,
        });
        client.update(ctx, |view, _| view.set_attached(locator));
    }

    fn detach(&self, _: &PaneGroup, _: DetachType, ctx: &mut ViewContext<PaneGroup>) {
        let client = self.client(ctx);
        client.update(ctx, |view, _| view.set_attached(None));
        ctx.unsubscribe_to_view(&client);
        ctx.unsubscribe_to_view(&self.view);
    }

    fn snapshot(&self, _: &AppContext) -> LeafContents {
        LeafContents::ApiClient
    }

    fn focus(&self, ctx: &mut ViewContext<PaneGroup>) {
        self.client(ctx).update(ctx, |view, ctx| view.focus(ctx));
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
