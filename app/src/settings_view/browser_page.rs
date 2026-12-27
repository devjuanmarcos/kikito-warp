//! The "Navegador" settings page: preferences of the project browser pane.

use enum_iterator::all;
use warp_core::settings::Setting as _;
use warp_errors::report_if_error;
use warpui::elements::Element;
use warpui::{AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle};

use super::SettingsSection;
use super::features_page::SETTINGS_SELECT_WIDTH;
use super::kt_style::apply_kikito_select_style;
use super::settings_page::{
    Category, LocalOnlyIconState, MatchData, PageTitle, PageType, SettingsPageMeta,
    SettingsPageViewHandle, SettingsWidget, render_dropdown_item,
};
use crate::appearance::Appearance;
use crate::browser_settings::{BrowserSettings, SearchEngine};
use crate::view_components::{Dropdown, DropdownItem};

const PAGE_TITLE: &str = "Navegador";
const PAGE_DESCRIPTION: &str = "Como o navegador dos projetos trata o que você digita na barra \
     de endereço.";

pub struct BrowserPageView {
    page: PageType<Self>,
    search_engine_dropdown: ViewHandle<Dropdown<BrowserPageAction>>,
}

impl BrowserPageView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let search_engine_dropdown = ctx.add_typed_action_view(|ctx| {
            let mut dropdown = Dropdown::new(ctx);
            apply_kikito_select_style(&mut dropdown, SETTINGS_SELECT_WIDTH, ctx);
            dropdown.set_items(
                all::<SearchEngine>()
                    .map(|engine| {
                        DropdownItem::new(
                            engine.label(),
                            BrowserPageAction::SetSearchEngine(engine),
                        )
                    })
                    .collect(),
                ctx,
            );
            dropdown
        });
        Self::sync_search_engine_dropdown(&search_engine_dropdown, ctx);

        ctx.subscribe_to_model(&BrowserSettings::handle(ctx), |me, _, _, ctx| {
            Self::sync_search_engine_dropdown(&me.search_engine_dropdown, ctx);
            ctx.notify();
        });

        Self {
            page: Self::build_page(),
            search_engine_dropdown,
        }
    }

    fn build_page() -> PageType<Self> {
        PageType::new_categorized(
            vec![Category::new(
                "Busca",
                vec![Box::new(SearchEngineWidget) as Box<dyn SettingsWidget<View = Self>>],
            )],
            Some(PageTitle::new(PAGE_TITLE).with_description(PAGE_DESCRIPTION)),
        )
    }

    fn sync_search_engine_dropdown(
        dropdown: &ViewHandle<Dropdown<BrowserPageAction>>,
        ctx: &mut ViewContext<Self>,
    ) {
        let selected = search_engine_index(*BrowserSettings::as_ref(ctx).search_engine);
        dropdown.update(ctx, |dropdown, ctx| {
            dropdown.set_selected_by_index(selected, ctx);
        });
    }
}

/// Position of `engine` among the dropdown items, which follow the declaration order of
/// [`SearchEngine`].
fn search_engine_index(engine: SearchEngine) -> usize {
    all::<SearchEngine>()
        .position(|candidate| candidate == engine)
        .unwrap_or(0)
}

impl Entity for BrowserPageView {
    type Event = ();
}

impl View for BrowserPageView {
    fn ui_name() -> &'static str {
        "BrowserPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BrowserPageAction {
    SetSearchEngine(SearchEngine),
}

impl TypedActionView for BrowserPageView {
    type Action = BrowserPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            BrowserPageAction::SetSearchEngine(engine) => {
                let engine = *engine;
                BrowserSettings::handle(ctx).update(ctx, |settings, ctx| {
                    report_if_error!(settings.search_engine.set_value(engine, ctx));
                });
            }
        }
        ctx.notify();
    }
}

impl SettingsPageMeta for BrowserPageView {
    fn section() -> SettingsSection {
        SettingsSection::Browser
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page.update_filter(query, ctx)
    }

    // The browser pane only exists in Windows and macOS builds with the project browser compiled in.
    fn should_render(&self, _ctx: &AppContext) -> bool {
        cfg!(all(
            any(windows, target_os = "macos"),
            feature = "local_fs",
            feature = "project-browser"
        ))
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<BrowserPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<BrowserPageView>) -> Self {
        SettingsPageViewHandle::Browser(view_handle)
    }
}

struct SearchEngineWidget;

impl SettingsWidget for SearchEngineWidget {
    type View = BrowserPageView;

    fn search_terms(&self) -> &str {
        "motor de busca pesquisa barra de endereço omnibox duckduckgo google bing brave startpage \
         navegador search engine address bar browser"
    }

    fn render(
        &self,
        view: &Self::View,
        appearance: &Appearance,
        _app: &AppContext,
    ) -> Box<dyn Element> {
        render_dropdown_item(
            appearance,
            "Motor de busca",
            Some(
                "Usado quando o texto da barra de endereço não é um endereço. Endereços locais, \
                 como localhost:3000, abrem direto.",
            ),
            None,
            LocalOnlyIconState::Hidden,
            None,
            &view.search_engine_dropdown,
        )
    }
}

#[cfg(test)]
#[path = "browser_page_tests.rs"]
mod tests;
