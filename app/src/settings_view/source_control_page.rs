//! The "Controle de versão" settings page: preferences of the project's source control panel.

use warp_core::settings::ToggleableSetting as _;
use warp_errors::report_if_error;
use warpui::elements::Element;
use warpui::keymap::ContextPredicate;
use warpui::ui_components::components::UiComponent;
use warpui::ui_components::switch::SwitchStateHandle;
use warpui::{
    Action, AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
};

use super::settings_page::{
    Category, MatchData, PageTitle, PageType, SettingsPageMeta, SettingsPageViewHandle,
    SettingsWidget, render_body_item,
};
use super::{
    LocalOnlyIconState, SettingsAction, SettingsSection, ToggleSettingActionPair, ToggleState,
};
use crate::appearance::Appearance;
use crate::workspace::view::{
    GIT_GRAPH_CURRENT_BRANCH_ONLY_FLAG, REMEMBER_COLLAPSED_GIT_SECTIONS_FLAG, SourceControlSettings,
};

const PAGE_TITLE: &str = "Controle de versão";
const PAGE_DESCRIPTION: &str = "Como o painel de controle de versão dos projetos mostra o grafo \
     de commits e o que ele guarda entre uma sessão e outra.";

pub struct SourceControlPageView {
    page: PageType<Self>,
}

impl SourceControlPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        ctx.subscribe_to_model(&SourceControlSettings::handle(ctx), |_, _, _, ctx| {
            ctx.notify();
        });
        Self {
            page: Self::build_page(),
        }
    }

    fn build_page() -> PageType<Self> {
        PageType::new_categorized(
            vec![
                Category::new(
                    "Grafo",
                    vec![Box::new(GraphCurrentBranchOnlyWidget::default())
                        as Box<dyn SettingsWidget<View = Self>>],
                ),
                Category::new(
                    "Painel",
                    vec![Box::new(RememberCollapsedSectionsWidget::default())
                        as Box<dyn SettingsWidget<View = Self>>],
                ),
            ],
            Some(PageTitle::new(PAGE_TITLE).with_description(PAGE_DESCRIPTION)),
        )
    }
}

impl Entity for SourceControlPageView {
    type Event = ();
}

impl View for SourceControlPageView {
    fn ui_name() -> &'static str {
        "SourceControlPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SourceControlPageAction {
    ToggleGraphCurrentBranchOnly,
    ToggleRememberCollapsedSections,
}

impl TypedActionView for SourceControlPageView {
    type Action = SourceControlPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            SourceControlPageAction::ToggleGraphCurrentBranchOnly => {
                SourceControlSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(
                        settings
                            .graph_current_branch_only
                            .toggle_and_save_value(ctx)
                    );
                });
            }
            SourceControlPageAction::ToggleRememberCollapsedSections => {
                SourceControlSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(
                        settings
                            .remember_collapsed_sections
                            .toggle_and_save_value(ctx)
                    );
                });
            }
        }
        ctx.notify();
    }
}

impl SettingsPageMeta for SourceControlPageView {
    fn section() -> SettingsSection {
        SettingsSection::SourceControl
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page.update_filter(query, ctx)
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<SourceControlPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<SourceControlPageView>) -> Self {
        SettingsPageViewHandle::SourceControl(view_handle)
    }
}

pub fn init_actions_from_parent_view<T: Action + Clone>(
    app: &mut AppContext,
    context: &ContextPredicate,
    builder: fn(SettingsAction) -> T,
) {
    ToggleSettingActionPair::add_toggle_setting_action_pairs_as_bindings(
        vec![
            ToggleSettingActionPair::new(
                "grafo só com a branch atual",
                builder(SettingsAction::SourceControl(
                    SourceControlPageAction::ToggleGraphCurrentBranchOnly,
                )),
                context,
                GIT_GRAPH_CURRENT_BRANCH_ONLY_FLAG,
            ),
            ToggleSettingActionPair::new(
                "restauração das seções recolhidas do controle de versão",
                builder(SettingsAction::SourceControl(
                    SourceControlPageAction::ToggleRememberCollapsedSections,
                )),
                context,
                REMEMBER_COLLAPSED_GIT_SECTIONS_FLAG,
            ),
        ],
        app,
    );
}

#[derive(Default)]
struct GraphCurrentBranchOnlyWidget {
    switch_state: SwitchStateHandle,
}

impl SettingsWidget for GraphCurrentBranchOnlyWidget {
    type View = SourceControlPageView;

    fn search_terms(&self) -> &str {
        "grafo commits histórico branch atual só a atual todas filtro git controle de versão \
         graph history current branch only filter source control"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        render_body_item::<SourceControlPageAction>(
            "Mostrar só a branch atual no grafo".into(),
            None,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            appearance
                .ui_builder()
                .kikito_switch(self.switch_state.clone())
                .check(*SourceControlSettings::as_ref(app).graph_current_branch_only)
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(
                        SourceControlPageAction::ToggleGraphCurrentBranchOnly,
                    );
                })
                .finish(),
            Some(
                "O grafo abre com os commits alcançáveis a partir da branch atual. O filtro \
                 \"Só a atual\" / \"Todas\" do painel muda esta mesma opção."
                    .into(),
            ),
        )
    }
}

#[derive(Default)]
struct RememberCollapsedSectionsWidget {
    switch_state: SwitchStateHandle,
}

impl SettingsWidget for RememberCollapsedSectionsWidget {
    type View = SourceControlPageView;

    fn search_terms(&self) -> &str {
        "lembrar seções recolhidas painel alterações stashes grafo repositórios restaurar git \
         controle de versão remember collapsed sections panel restore source control"
    }

    fn render(
        &self,
        _view: &Self::View,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        render_body_item::<SourceControlPageAction>(
            "Lembrar seções recolhidas".into(),
            None,
            LocalOnlyIconState::Hidden,
            ToggleState::Enabled,
            appearance,
            appearance
                .ui_builder()
                .kikito_switch(self.switch_state.clone())
                .check(*SourceControlSettings::as_ref(app).remember_collapsed_sections)
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(
                        SourceControlPageAction::ToggleRememberCollapsedSections,
                    );
                })
                .finish(),
            Some(
                "Repositórios, Alterações, Stashes, Grafo e os grupos de arquivos voltam \
                 recolhidos ou abertos como você deixou ao reabrir o Kikito Terminal."
                    .into(),
            ),
        )
    }
}
