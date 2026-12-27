//! Browser pane: tab strip and address bar stacked above the native page. The pane
//! header is not used because the framework clips custom headers to a single 34px row. Measurements follow the "Kikito Terminal — Design System + Navegador"
//! canvas (artboards 03–04).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use project_browser::{
    BrowserTabId, ProjectId, RuntimeBinding, SessionOwner, StoredSession, StoredTab,
};
use uuid::Uuid;
use warp_core::ui::Icon;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::clipboard::ClipboardContent;
use warpui::elements::{
    Align, Border, CacheOption, ChildAnchor, ChildView, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, Element, Expanded, Flex, Hoverable, Image, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Radius,
    Rect, SavePosition, Shrinkable, Stack, Text,
};
use warpui::geometry::rect::RectF;
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::windowing::browser::BrowserInputSurface;
use warpui::{
    AppContext, Entity, EntityId, EventContext, ModelHandle, SingletonEntity, TypedActionView,
    View, ViewContext, ViewHandle, WindowId,
};

use super::extensions::BrowserExtension;
use super::responsive::{Emulation, ResponsiveState};
use super::split::{CloseScope, Side, SplitPairs, StripItem, tabs_to_close};
use super::view_menu::{TabGroup, TabMenuState, TabSplit};
use super::{BrowserCoordinator, BrowserNavigationAction, PendingTabOperation};
use crate::appearance::Appearance;
use crate::browser_settings::BrowserSettings;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};
use crate::pane_group::focus_state::PaneFocusHandle;
use crate::pane_group::pane::view::{HeaderContent, HeaderRenderContext};
use crate::pane_group::{BackingView, PaneConfiguration, PaneEvent};
use crate::workspace::PaneViewLocator;
use warpui::assets::asset_cache::AssetSource;

const TAB_STRIP_HEIGHT: f32 = 34.;
const ADDRESS_BAR_HEIGHT: f32 = 40.;
const OMNIBOX_HEIGHT: f32 = 28.;
const TAB_HEIGHT: f32 = 26.;
const TAB_MIN_WIDTH: f32 = 72.;
/// Preferred widths from artboard 04: the selected tab is wider than the others.
const TAB_WIDTH: f32 = 160.;
const ACTIVE_TAB_WIDTH: f32 = 180.;
/// Centers the 12px single-line editor inside the 26px inner height of the omnibox pill.
const OMNIBOX_TEXT_TOP: f32 = 5.;

type MouseStateKey = (Option<EntityId>, &'static str, u64);

thread_local! {
    static MOUSE_STATES: RefCell<HashMap<MouseStateKey, MouseStateHandle>> =
        RefCell::new(HashMap::new());
    /// The view being rendered, so two browser panes never share hover state.
    static RENDERING_VIEW: Cell<Option<EntityId>> = const { Cell::new(None) };
}

pub(super) fn mouse_state(kind: &'static str, id: u64) -> MouseStateHandle {
    let view = RENDERING_VIEW.with(Cell::get);
    MOUSE_STATES.with(|states| {
        states
            .borrow_mut()
            .entry((view, kind, id))
            .or_default()
            .clone()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BrowserAction {
    NewTab,
    SelectTab(BrowserTabId),
    CloseTab(BrowserTabId),
    OpenTabMenu(BrowserTabId),
    ReloadTab(BrowserTabId),
    DuplicateTab(BrowserTabId),
    PinTab(BrowserTabId, bool),
    MuteTab(BrowserTabId, bool),
    CopyAddress(BrowserTabId),
    OpenTabExternal(BrowserTabId),
    /// Closes several tabs around the given one.
    CloseTabs(BrowserTabId, CloseScope),
    /// Reopens the last tab closed in the group shown.
    RestoreTab,
    SelectGroup(SessionOwner),
    Navigate(BrowserNavigationAction),
    TakeControl(BrowserTabId),
    ReturnControl(BrowserTabId),
    OpenDevTools,
    OpenExternal,
    ToggleMenu,
    CloseMenu,
    SubmitAddress,
    PagePressed,
    FocusAddress,
    /// Starts or stops choosing an element of the selected page for the agent in the terminal.
    TogglePicker,
    ShowTabToAgent(BrowserTabId),
    /// Opens the extension's panel beside the selected tab, or closes it. The value is the
    /// extension's position in the toolbar.
    ToggleExtension(usize),
    ToggleResponsive,
    ToggleResponsiveMenu,
    CloseResponsiveMenu,
    ResponsivePreset(Option<usize>),
    RotateResponsive,
    ResponsiveDpr(u8),
    ResponsiveWidth(u32),
    /// Turns responsive mode on at a preset in one step.
    ResponsiveQuick(usize),
    ToggleResponsiveQuickMenu,
    CloseResponsiveQuickMenu,
    ResponsiveOff,
    SplitWith(BrowserTabId),
    Unsplit(BrowserTabId),
    /// A tab chip is being dragged; the point is the chip's center in window coordinates.
    TabDragged {
        tab: BrowserTabId,
        x: i32,
        y: i32,
    },
    TabDropped(BrowserTabId),
    /// The split divider is being dragged; `x` is its center in window coordinates.
    ResizeSplit {
        x: i32,
    },
    /// A press on one half of the split view makes that half's tab the selected one.
    FocusSplitPage(BrowserTabId),
}

/// Share of the page area kept by the page when an extension panel opens beside it.
const PANEL_PAGE_RATIO: f32 = 0.68;

/// Size of a page loaded before the pane was ever laid out, a common laptop screen.
const UNSHOWN_PAGE: (f32, f32) = (1280., 800.);

/// Closed tabs each pane remembers for reopening.
const CLOSED_TABS: usize = 50;

/// An address on its way to becoming a tab.
struct NewTab {
    owner: SessionOwner,
    url: String,
    /// Loads the page off screen and leaves the selected tab, group and focus alone.
    background: bool,
    /// Name the caller uses to ask for the page later.
    request: Option<Uuid>,
}

/// What became of a tab opened with a `request`.
enum RequestedTab {
    Opening,
    Open(BrowserTabId),
    Failed(String),
}

/// How an agent names a page.
pub(crate) enum PageSelector {
    Target(String),
    Request(Uuid),
}

/// The page of a tab, for the agent that works on it.
pub(crate) struct AgentPage {
    /// `None` while the page is still being created.
    pub(crate) target_id: Option<String>,
    /// The terminal whose group the tab is in; `None` for the user's own tabs.
    pub(crate) terminal_session: Option<Uuid>,
    pub(crate) error: Option<String>,
}

struct ExtensionPanel {
    extension: BrowserExtension,
    /// The tab the panel acts on.
    anchor: BrowserTabId,
    /// The native page the panel was loaded in.
    opened_in: Option<RuntimeBinding>,
}

pub(crate) struct BrowserView {
    view_id: EntityId,
    project: ProjectId,
    owner: SessionOwner,
    omnibox: ViewHandle<EditorView>,
    configuration: ModelHandle<PaneConfiguration>,
    coordinator: ModelHandle<BrowserCoordinator>,
    /// Tab and address last written to the omnibox.
    shown: Option<(BrowserTabId, String)>,
    error: Option<String>,
    page_error: Option<(BrowserTabId, String)>,
    menu_open: bool,
    /// The tab whose context menu is open.
    tab_menu: Option<BrowserTabId>,
    extensions: Vec<BrowserExtension>,
    /// Tabs showing the panel of an extension.
    panels: HashMap<BrowserTabId, ExtensionPanel>,
    /// Unique per view so two browser panes never read each other's layout.
    page_area_id: String,
    /// Set while the pane is part of a pane group. A pane kept only for undo-close must not show
    /// or create native pages.
    attached: Option<PaneViewLocator>,
    /// False while the pane's workspace tab isn't the active one. Its pages are then left out of
    /// the scene, but WebView2 keeps rendering and running timers until told they're hidden.
    on_screen: bool,
    /// Keyboard focus belongs to the web content rather than the address bar.
    content_focused: bool,
    /// The coordinator accepts one metadata write at a time; the latest user intent waits here.
    queued: Option<BrowserAction>,
    /// Tabs to open once the coordinator is free. Kept apart from `queued`, so neither a click nor
    /// another agent discards one.
    queued_tabs: VecDeque<NewTab>,
    requested: HashMap<Uuid, RequestedTab>,
    /// Tabs still to close; each close is its own metadata write.
    closing: VecDeque<BrowserTabId>,
    /// Group and address of the tabs the user closed, latest last.
    closed: Vec<(SessionOwner, String)>,
    window_id: WindowId,
    /// Responsive settings per tab; tabs without an entry use the defaults, switched off.
    responsive: HashMap<BrowserTabId, ResponsiveState>,
    responsive_menu_open: bool,
    responsive_quick_open: bool,
    /// Settings a tab starts from the first time responsive mode is turned on for it.
    last_responsive: ResponsiveState,
    responsive_width: ViewHandle<EditorView>,
    responsive_height: ViewHandle<EditorView>,
    /// Device metrics last sent to each page, keyed by the page instance they were sent to.
    emulation: Rc<RefCell<HashMap<BrowserTabId, (usize, Emulation)>>>,
    splits: SplitPairs<BrowserTabId>,
    /// The dragged tab and the half of the page area it would be dropped in.
    drop_target: Option<(BrowserTabId, Side)>,
    picking: Option<show::Picking>,
}

impl BrowserView {
    pub(crate) fn new(project: ProjectId, project_name: &str, ctx: &mut ViewContext<Self>) -> Self {
        let configuration = ctx.add_model(|ctx| {
            let mut configuration = PaneConfiguration::new("");
            configuration.set_title(format!("Navegador · {project_name}"), ctx);
            configuration
        });
        let ui_text = TextOptions::ui_text(Some(12.), Appearance::as_ref(ctx));
        let omnibox = ctx.add_typed_action_view(|ctx| {
            let mut editor = EditorView::single_line(
                SingleLineEditorOptions {
                    text: ui_text,
                    select_all_on_focus: true,
                    ..Default::default()
                },
                ctx,
            );
            editor.set_placeholder_text("Buscar ou digitar endereço", ctx);
            editor
        });
        ctx.subscribe_to_view(&omnibox, |me, _, event, ctx| match event {
            EditorEvent::Enter => me.handle_browser_action(&BrowserAction::SubmitAddress, ctx),
            EditorEvent::Escape => {
                me.menu_open = false;
                me.sync_omnibox(ctx);
            }
            EditorEvent::Focused => {
                me.content_focused = false;
                me.return_keyboard_to_host(ctx);
                ctx.notify();
            }
            EditorEvent::Blurred => ctx.notify(),
            _ => {}
        });
        let responsive_width = Self::responsive_input(ctx);
        let responsive_height = Self::responsive_input(ctx);
        let coordinator = BrowserCoordinator::handle(ctx);
        ctx.observe(&coordinator, |me, _, ctx| me.on_coordinator_changed(ctx));
        ctx.subscribe_to_model(&Appearance::handle(ctx), |me, _, _, ctx| {
            me.coordinator.update(ctx, |coordinator, ctx| {
                coordinator.sync_native_page_background(ctx)
            });
        });
        let mut view = Self {
            view_id: ctx.view_id(),
            project,
            owner: SessionOwner {
                project_id: project,
                terminal_session_id: None,
            },
            omnibox,
            configuration,
            coordinator,
            shown: None,
            error: None,
            page_error: None,
            menu_open: false,
            tab_menu: None,
            // WebKit cannot load Chrome extensions.
            extensions: if cfg!(windows) {
                super::extensions::installed(&super::native::browser_data_dir())
            } else {
                Vec::new()
            },
            panels: HashMap::new(),
            page_area_id: format!("project-browser-page-area-{}", ctx.view_id()),
            attached: None,
            on_screen: true,
            content_focused: false,
            queued: None,
            queued_tabs: VecDeque::new(),
            requested: HashMap::new(),
            closing: VecDeque::new(),
            closed: Vec::new(),
            window_id: ctx.window_id(),
            responsive: HashMap::new(),
            responsive_menu_open: false,
            responsive_quick_open: false,
            last_responsive: ResponsiveState::default(),
            responsive_width,
            responsive_height,
            emulation: Rc::default(),
            splits: SplitPairs::default(),
            drop_target: None,
            picking: None,
        };
        view.sync_omnibox(ctx);
        view.sync_responsive_inputs(ctx);
        view
    }

    pub(crate) fn project(&self) -> ProjectId {
        self.project
    }

    pub(crate) fn configuration(&self) -> ModelHandle<PaneConfiguration> {
        self.configuration.clone()
    }

    pub(crate) fn locator(&self) -> Option<PaneViewLocator> {
        self.attached
    }

    pub(crate) fn set_attached(
        &mut self,
        locator: Option<PaneViewLocator>,
        ctx: &mut ViewContext<Self>,
    ) {
        self.attached = locator;
        self.window_id = ctx.window_id();
        if locator.is_some() {
            self.on_coordinator_changed(ctx);
        } else {
            self.queued = None;
            self.queued_tabs.clear();
            self.closing.clear();
            if !self.other_presenter_attached(ctx) {
                self.hide_pages(ctx);
            }
        }
    }

    pub(crate) fn set_on_screen(&mut self, on_screen: bool, ctx: &mut ViewContext<Self>) {
        if self.on_screen == on_screen {
            return;
        }
        self.on_screen = on_screen;
        if self.attached.is_none() {
            return;
        }
        self.sync_page_visibility(ctx);
    }

    /// Another attached pane, in any window, already presents this project's pages.
    pub(crate) fn other_presenter_attached(&self, ctx: &AppContext) -> bool {
        ctx.window_ids().any(|window| {
            ctx.views_of_type::<BrowserView>(window)
                .into_iter()
                .flatten()
                .any(|view| {
                    let view = view.as_ref(ctx);
                    view.view_id != self.view_id
                        && view.project == self.project
                        && view.attached.is_some()
                })
        })
    }

    /// Frees the renderers of this project's pages once the pane is closed for good.
    pub(crate) fn release_pages(&mut self, ctx: &mut ViewContext<Self>) {
        if self.other_presenter_attached(ctx) {
            return;
        }
        for session in self.sessions(ctx) {
            for tab in session.tabs {
                let binding = self
                    .coordinator
                    .as_ref(ctx)
                    .native_page(tab.id, ctx)
                    .map(|(binding, _)| binding);
                if let Some(binding) = binding {
                    let result = self.coordinator.update(ctx, |coordinator, ctx| {
                        coordinator.retire_native_page(&binding, ctx)
                    });
                    if let Err(error) = result {
                        log::warn!("Browser page release failed: {error}");
                    }
                }
            }
        }
    }

    fn sessions(&self, app: &AppContext) -> Vec<StoredSession> {
        self.coordinator
            .as_ref(app)
            .model()
            .map(|model| {
                model
                    .sessions_for_project(self.project)
                    .into_iter()
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn current_session(&self, app: &AppContext) -> Option<StoredSession> {
        self.sessions(app)
            .into_iter()
            .find(|session| session.owner == self.owner)
    }

    /// Link and name of each Claude artifact open in a tab.
    pub(crate) fn artifact_pages(&self, app: &AppContext) -> Vec<(String, String)> {
        self.sessions(app)
            .into_iter()
            .flat_map(|session| session.tabs)
            .filter_map(|tab| kikito_designs::artifact_page(tab.url.as_str(), &tab.title))
            .collect()
    }

    fn selected_tab(&self, app: &AppContext) -> Option<StoredTab> {
        let session = self.current_session(app)?;
        let selected = session
            .selected_tab
            .or_else(|| session.tabs.first().map(|tab| tab.id))?;
        session.tabs.into_iter().find(|tab| tab.id == selected)
    }

    fn displayed(&self, app: &AppContext) -> Option<(BrowserTabId, String)> {
        self.selected_tab(app).map(|tab| {
            let url = tab.url.to_string();
            (
                tab.id,
                if url == "about:blank" {
                    String::new()
                } else {
                    url
                },
            )
        })
    }

    fn sync_omnibox(&mut self, ctx: &mut ViewContext<Self>) {
        let current = self.displayed(ctx);
        let text = current
            .as_ref()
            .map(|(_, url)| url.clone())
            .unwrap_or_default();
        self.omnibox.update(ctx, |editor, ctx| {
            editor.set_buffer_text_ignoring_undo(&text, ctx)
        });
        self.shown = current;
        ctx.notify();
    }

    fn on_coordinator_changed(&mut self, ctx: &mut ViewContext<Self>) {
        if self.attached.is_none() {
            return;
        }
        let current = self.displayed(ctx);
        if current != self.shown {
            let tab_changed =
                current.as_ref().map(|(tab, _)| *tab) != self.shown.as_ref().map(|(tab, _)| *tab);
            let typed = self.omnibox.as_ref(ctx).buffer_text(ctx);
            let untouched = self
                .shown
                .as_ref()
                .map_or(typed.is_empty(), |(_, url)| *url == typed);
            // Text the user is still typing survives a redirect of the same tab, nothing else.
            if tab_changed || untouched || !self.omnibox.is_focused(ctx) {
                self.sync_omnibox(ctx);
            }
            if tab_changed {
                self.responsive_menu_open = false;
                self.sync_responsive_inputs(ctx);
            }
        }
        self.forget_closed_tabs(ctx);
        if self.queued.is_none() {
            self.queued = self.orphaned_panel(ctx).map(BrowserAction::CloseTab);
        }
        if !self.coordinator.as_ref(ctx).is_saving_metadata()
            && let Some(action) = self.queued.take()
        {
            self.handle_browser_action(&action, ctx);
        }
        self.close_queued_tabs(ctx);
        self.queue_new_windows(ctx);
        if !self.coordinator.as_ref(ctx).is_saving_metadata()
            && let Some(tab) = self.queued_tabs.pop_front()
        {
            self.create_tab(tab, ctx);
        }
        self.ensure_selected_page(false, ctx);
        self.open_pending_panels(ctx);
        self.sync_page_visibility(ctx);
        ctx.notify();
    }

    /// Only the selected tab's native page of an attached view may cover the content area.
    fn sync_page_visibility(&mut self, ctx: &mut ViewContext<Self>) {
        if self.attached.is_none() {
            return;
        }
        let owner = self.owner;
        let visible_tabs = if self.on_screen {
            self.visible_tabs(ctx)
        } else {
            Vec::new()
        };
        let visible_tabs = &visible_tabs;
        let pages = self
            .sessions(ctx)
            .into_iter()
            .flat_map(|session| {
                let owned = session.owner == owner;
                session
                    .tabs
                    .into_iter()
                    .map(move |tab| (tab.id, owned && visible_tabs.contains(&tab.id)))
            })
            .collect();
        // A page hidden since the last layout keeps its old size; resizing it while it is shown
        // would compose a stretched or blank frame.
        let area = ctx.element_position_by_id(self.page_area_id.as_str());
        for (tab, visible) in shown_first(pages) {
            let Some((binding, page)) = self.coordinator.as_ref(ctx).native_page(tab, ctx) else {
                continue;
            };
            let resized = match self.page_bounds(tab, area, ctx) {
                Some(bounds) if visible && !page.is_visible() => page.set_bounds(bounds),
                Some(_) | None => Ok(()),
            };
            let awake = !visible && self.coordinator.as_ref(ctx).is_tab_awake(tab);
            let shown = resized.and_then(|()| {
                if awake {
                    page.run_off_screen()
                } else {
                    page.set_visible(visible)
                }
            });
            if let Err(error) = shown {
                self.error = Some(error.to_string());
            } else if page.awaits_first_frame() {
                self.coordinator.update(ctx, |coordinator, ctx| {
                    coordinator.reveal_native_page(binding, page, ctx)
                });
            }
        }
        self.coordinator
            .update(ctx, |coordinator, ctx| coordinator.native_pages_hidden(ctx));
    }

    pub(crate) fn hide_pages(&self, ctx: &mut ViewContext<Self>) {
        for session in self.sessions(ctx) {
            for tab in session.tabs {
                if let Some((_, page)) = self.coordinator.as_ref(ctx).native_page(tab.id, ctx) {
                    let _ = page.set_visible(false);
                }
            }
        }
        self.coordinator
            .update(ctx, |coordinator, ctx| coordinator.native_pages_hidden(ctx));
    }

    fn submit_address(&mut self, ctx: &mut ViewContext<Self>) {
        let text = self.omnibox.as_ref(ctx).buffer_text(ctx);
        let engine = *BrowserSettings::as_ref(ctx).search_engine;
        let Some(url) = project_browser::omnibox::address(&text, engine.omnibox_id()) else {
            return;
        };
        match self.selected_tab(ctx) {
            Some(tab) => {
                let tab_id = tab.id;
                self.shown = Some((tab_id, text));
                let pending = self.coordinator.update(ctx, |coordinator, ctx| {
                    coordinator.navigate_project_tab(tab_id, url.as_str(), ctx)
                });
                self.await_tab_operation(pending, ctx);
            }
            None => self.open_tab(self.owner, url.as_str(), ctx),
        }
    }

    fn tab_of_target(
        &self,
        target_id: &str,
        app: &AppContext,
    ) -> Option<(SessionOwner, BrowserTabId)> {
        self.sessions(app).into_iter().find_map(|session| {
            let tab = session.tabs.iter().find(|tab| {
                self.coordinator
                    .as_ref(app)
                    .native_page(tab.id, app)
                    .is_some_and(|(binding, _)| binding.target_id() == target_id)
            })?;
            Some((session.owner, tab.id))
        })
    }

    /// Keeps the page `selector` names running off screen, creating it again if it was released.
    /// `None` when this browser has no such tab.
    pub(crate) fn wake_page(
        &mut self,
        selector: &PageSelector,
        ctx: &mut ViewContext<Self>,
    ) -> Option<AgentPage> {
        let (owner, tab) = match selector {
            PageSelector::Target(target_id) => self.tab_of_target(target_id, ctx)?,
            PageSelector::Request(request) => match self.requested.get(request)? {
                RequestedTab::Opening => {
                    return Some(AgentPage {
                        target_id: None,
                        terminal_session: None,
                        error: None,
                    });
                }
                RequestedTab::Failed(error) => {
                    return Some(AgentPage {
                        target_id: None,
                        terminal_session: None,
                        error: Some(error.clone()),
                    });
                }
                RequestedTab::Open(tab) => {
                    let tab = *tab;
                    (self.find_tab(tab, ctx)?.0, tab)
                }
            },
        };
        self.coordinator
            .update(ctx, |coordinator, ctx| coordinator.keep_tab_awake(tab, ctx));
        self.ensure_native_page(tab, false, ctx);
        let coordinator = self.coordinator.as_ref(ctx);
        Some(AgentPage {
            target_id: coordinator
                .native_page(tab, ctx)
                .map(|(binding, _)| binding.target_id().to_owned()),
            terminal_session: owner.terminal_session_id,
            error: coordinator.native_page_error(tab).map(str::to_owned),
        })
    }

    /// Opens the new windows this project's pages asked for as tabs next to them.
    fn queue_new_windows(&mut self, ctx: &mut ViewContext<Self>) {
        let owners: HashMap<_, _> = self
            .sessions(ctx)
            .into_iter()
            .flat_map(|session| {
                session
                    .tabs
                    .into_iter()
                    .map(move |tab| (tab.id, session.owner))
            })
            .collect();
        let tabs = owners.keys().copied().collect();
        let asked = self
            .coordinator
            .update(ctx, |coordinator, _| coordinator.take_new_windows(&tabs));
        for (opener, url) in asked {
            let Some(owner) = owners.get(&opener) else {
                continue;
            };
            // Only a page the user is looking at may change what is on screen.
            let shown =
                self.on_screen && *owner == self.owner && self.visible_tabs(ctx).contains(&opener);
            self.queued_tabs.push_back(NewTab {
                owner: *owner,
                url,
                background: !shown,
                request: None,
            });
        }
    }

    /// Opens omnibox-style input in a tab of `terminal_session`'s group without showing it.
    pub(crate) fn open_in_background(
        &mut self,
        text: &str,
        terminal_session: Option<Uuid>,
        request: Option<Uuid>,
        ctx: &mut ViewContext<Self>,
    ) {
        let engine = *BrowserSettings::as_ref(ctx).search_engine;
        let Some(url) = project_browser::omnibox::address(text, engine.omnibox_id()) else {
            if let Some(request) = request {
                let error = format!("Endereço inválido: {text}");
                self.requested.insert(request, RequestedTab::Failed(error));
            }
            return;
        };
        if let Some(request) = request {
            self.requested.insert(request, RequestedTab::Opening);
        }
        self.queue_tab(
            NewTab {
                owner: SessionOwner {
                    project_id: self.owner.project_id,
                    terminal_session_id: terminal_session,
                },
                url: url.to_string(),
                background: true,
                request,
            },
            ctx,
        );
    }

    /// Opens `tab` now, or after the tabs already waiting for the coordinator.
    fn queue_tab(&mut self, tab: NewTab, ctx: &mut ViewContext<Self>) {
        if self.coordinator.as_ref(ctx).is_saving_metadata() || !self.queued_tabs.is_empty() {
            self.queued_tabs.push_back(tab);
        } else {
            self.create_tab(tab, ctx);
        }
    }

    /// Brings the tab of a DevTools target to the front of this browser.
    pub(crate) fn select_target(&mut self, target_id: &str, ctx: &mut ViewContext<Self>) -> bool {
        let Some((owner, tab)) = self.tab_of_target(target_id, ctx) else {
            return false;
        };
        if owner != self.owner {
            self.handle_browser_action(&BrowserAction::SelectGroup(owner), ctx);
        }
        self.handle_browser_action(&BrowserAction::SelectTab(tab), ctx);
        true
    }

    /// Opens a new tab for omnibox-style input: a URL, or text sent to the search engine. The tab
    /// goes to `terminal_session`'s tab group (the user's own group when `None`), which is shown.
    pub(crate) fn open_address(
        &mut self,
        text: &str,
        terminal_session: Option<Uuid>,
        ctx: &mut ViewContext<Self>,
    ) {
        let owner = SessionOwner {
            project_id: self.owner.project_id,
            terminal_session_id: terminal_session,
        };
        if owner != self.owner {
            self.owner = owner;
            self.sync_omnibox(ctx);
            self.on_coordinator_changed(ctx);
        }
        let engine = *BrowserSettings::as_ref(ctx).search_engine;
        match project_browser::omnibox::address(text, engine.omnibox_id()) {
            Some(url) => self.queue_tab(
                NewTab {
                    owner,
                    url: url.to_string(),
                    background: false,
                    request: None,
                },
                ctx,
            ),
            None => {
                self.error = Some(format!("Endereço inválido: {text}"));
                ctx.notify();
            }
        }
    }

    /// A tab the user opens becomes the selected one; the model only selects the first tab.
    fn open_tab(&mut self, owner: SessionOwner, url: &str, ctx: &mut ViewContext<Self>) {
        self.create_tab(
            NewTab {
                owner,
                url: url.to_owned(),
                background: false,
                request: None,
            },
            ctx,
        );
    }

    fn create_tab(&mut self, tab: NewTab, ctx: &mut ViewContext<Self>) {
        let NewTab {
            owner,
            url,
            background,
            request,
        } = tab;
        let pending = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.open_project_tab(owner, &url, ctx)
        });
        match pending {
            Ok(operation) => {
                ctx.spawn(
                    async move { operation.wait().await },
                    move |me, result, ctx| {
                        match result {
                            Ok(tab) if background => {
                                if let Some(request) = request {
                                    me.requested.insert(request, RequestedTab::Open(tab));
                                }
                                me.coordinator.update(ctx, |coordinator, ctx| {
                                    coordinator.keep_tab_awake(tab, ctx)
                                });
                                me.ensure_native_page(tab, true, ctx);
                            }
                            Ok(tab) => {
                                me.handle_browser_action(&BrowserAction::SelectTab(tab), ctx);
                                me.content_focused = false;
                                ctx.focus(&me.omnibox);
                            }
                            Err(error) => me.tab_failed(request, error),
                        }
                        ctx.notify();
                    },
                );
            }
            Err(error) => self.tab_failed(request, error),
        }
        ctx.notify();
    }

    /// Tells whoever asked for the tab: the agent that named it, or the user on screen.
    fn tab_failed(&mut self, request: Option<Uuid>, error: String) {
        match request {
            Some(request) => {
                self.requested.insert(request, RequestedTab::Failed(error));
            }
            None => self.error = Some(error),
        }
    }

    /// The tab showing `extension`'s panel for `tab`, which may be that very tab.
    fn panel_beside(
        &self,
        tab: BrowserTabId,
        extension: &BrowserExtension,
    ) -> Option<BrowserTabId> {
        self.panels
            .iter()
            .find(|(panel_tab, panel)| {
                panel.extension.id == extension.id && (**panel_tab == tab || panel.anchor == tab)
            })
            .map(|(panel_tab, _)| *panel_tab)
    }

    /// A panel whose page was closed; it has nothing left to act on.
    fn orphaned_panel(&self, app: &AppContext) -> Option<BrowserTabId> {
        let open: Vec<_> = self
            .sessions(app)
            .into_iter()
            .flat_map(|session| session.tabs.into_iter().map(|tab| tab.id))
            .collect();
        self.panels
            .iter()
            .find(|(_, panel)| !open.contains(&panel.anchor))
            .map(|(tab, _)| *tab)
    }

    fn toggle_extension(&mut self, index: usize, ctx: &mut ViewContext<Self>) {
        let (Some(extension), Some(anchor)) = (
            self.extensions.get(index).cloned(),
            self.selected_tab(ctx).map(|tab| tab.id),
        ) else {
            return;
        };
        if let Some(panel) = self.panel_beside(anchor, &extension) {
            self.handle_browser_action(&BrowserAction::CloseTab(panel), ctx);
            return;
        }
        // Another extension's panel is no page to attach to; use the page it belongs to.
        let anchor = self
            .panels
            .get(&anchor)
            .map_or(anchor, |panel| panel.anchor);
        let owner = self.owner;
        let pending = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.open_panel_tab(owner, anchor, ctx)
        });
        match pending {
            Ok(operation) => {
                ctx.spawn(
                    async move { operation.wait().await },
                    move |me, result, ctx| {
                        match result {
                            Ok(tab) => {
                                me.panels.insert(
                                    tab,
                                    ExtensionPanel {
                                        extension,
                                        anchor,
                                        opened_in: None,
                                    },
                                );
                                me.splits.split(anchor, tab, Side::Right);
                                me.splits.set_ratio(anchor, PANEL_PAGE_RATIO);
                                me.resize_visible_pages(ctx);
                                me.on_coordinator_changed(ctx);
                            }
                            Err(error) => me.error = Some(error),
                        }
                        ctx.notify();
                    },
                );
            }
            Err(error) => self.error = Some(error),
        }
        ctx.notify();
    }

    /// Loads panels whose native page was created, or recreated, since they were last loaded.
    fn open_pending_panels(&mut self, ctx: &mut ViewContext<Self>) {
        let Self {
            panels,
            coordinator,
            ..
        } = self;
        for (tab, panel) in panels {
            let page = coordinator.as_ref(ctx).native_page(*tab, ctx);
            let Some((binding, _)) = page else {
                continue;
            };
            if panel.opened_in.as_ref() == Some(&binding) {
                continue;
            }
            panel.opened_in = coordinator.update(ctx, |coordinator, ctx| {
                coordinator.open_extension_panel(*tab, panel.anchor, &panel.extension, ctx)
            });
        }
    }

    pub(super) fn tab_title(&self, tab: &StoredTab) -> String {
        match self.panels.get(&tab.id) {
            Some(panel) => panel.extension.name.clone(),
            None => tab_title(tab),
        }
    }

    fn await_tab_operation(
        &mut self,
        pending: Result<PendingTabOperation, String>,
        ctx: &mut ViewContext<Self>,
    ) {
        match pending {
            Ok(operation) => {
                ctx.spawn(async move { operation.wait().await }, |me, result, ctx| {
                    match result {
                        Ok(tab) => me.ensure_native_page(tab, true, ctx),
                        Err(error) => me.error = Some(error),
                    }
                    ctx.notify();
                });
            }
            Err(error) => self.error = Some(error),
        }
        ctx.notify();
    }

    /// Creates the native page for `tab` on demand. Restored tabs have metadata but no controller.
    /// A creation that already failed is only retried when the user asks (`retry`).
    fn ensure_native_page(&mut self, tab: BrowserTabId, retry: bool, ctx: &mut ViewContext<Self>) {
        if self.attached.is_none() {
            return;
        }
        let coordinator = self.coordinator.as_ref(ctx);
        if coordinator.native_page(tab, ctx).is_some() {
            self.sync_page_visibility(ctx);
            return;
        }
        if coordinator.is_native_page_pending(tab)
            || coordinator.pending_tab == Some(tab)
            || (!retry && coordinator.native_page_error(tab).is_some())
        {
            return;
        }
        // The surface repositions the page on its first paint, so a provisional rectangle is
        // enough when the content area has not been laid out yet.
        let area = ctx.element_position_by_id(self.page_area_id.as_str());
        let bounds = self
            .page_bounds(tab, area, ctx)
            .unwrap_or_else(|| RectF::new(vec2f(0., 0.), vec2f(UNSHOWN_PAGE.0, UNSHOWN_PAGE.1)));
        let window = ctx.window_id();
        let result = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.request_native_page(tab, window, bounds, ctx)
        });
        self.page_error = result.err().map(|error| (tab, error));
    }

    fn ensure_selected_page(&mut self, retry: bool, ctx: &mut ViewContext<Self>) {
        for tab in self.visible_tabs(ctx) {
            self.ensure_native_page(tab, retry, ctx);
        }
        let coordinator = self.coordinator.as_ref(ctx);
        let awake: Vec<_> = self
            .sessions(ctx)
            .into_iter()
            .flat_map(|session| session.tabs)
            .map(|tab| tab.id)
            .filter(|tab| {
                coordinator.is_tab_awake(*tab) && coordinator.native_page(*tab, ctx).is_none()
            })
            .collect();
        for tab in awake {
            self.ensure_native_page(tab, false, ctx);
        }
    }

    fn select_tab(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        let pending = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.select_project_tab(tab, ctx)
        });
        self.await_tab_operation(pending, ctx);
    }

    fn close_tab(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        let reopen = self
            .find_tab(tab, ctx)
            .filter(|(_, stored)| self.has_address(stored))
            .map(|(owner, stored)| (owner, stored.url.to_string()));
        let pending = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.close_project_tab(tab, ctx)
        });
        self.await_metadata(
            pending,
            move |me| {
                if let Some(reopen) = reopen {
                    if me.closed.len() == CLOSED_TABS {
                        me.closed.remove(0);
                    }
                    me.closed.push(reopen);
                }
            },
            ctx,
        );
    }

    /// Reports a failed metadata write; `saved` runs once it is stored.
    fn await_metadata(
        &mut self,
        pending: Result<PendingTabOperation, String>,
        saved: impl FnOnce(&mut Self) + 'static,
        ctx: &mut ViewContext<Self>,
    ) {
        match pending {
            Ok(operation) => {
                ctx.spawn(
                    async move { operation.wait().await },
                    move |me, result, ctx| {
                        match result {
                            Ok(_) => saved(me),
                            Err(error) => me.error = Some(error),
                        }
                        ctx.notify();
                    },
                );
            }
            Err(error) => self.error = Some(error),
        }
        ctx.notify();
    }

    fn find_tab(&self, tab: BrowserTabId, app: &AppContext) -> Option<(SessionOwner, StoredTab)> {
        self.sessions(app).into_iter().find_map(|session| {
            let owner = session.owner;
            let stored = session.tabs.into_iter().find(|stored| stored.id == tab)?;
            Some((owner, stored))
        })
    }

    fn has_address(&self, tab: &StoredTab) -> bool {
        tab.url.as_str() != "about:blank" && !self.panels.contains_key(&tab.id)
    }

    fn tabs_to_close(
        &self,
        session: &StoredSession,
        clicked: BrowserTabId,
        scope: CloseScope,
    ) -> Vec<BrowserTabId> {
        let ids: Vec<_> = session.tabs.iter().map(|tab| tab.id).collect();
        tabs_to_close(&ids, &self.splits, clicked, scope, |id| {
            session.tabs.iter().any(|tab| tab.id == id && tab.pinned)
        })
    }

    fn close_tabs(
        &mut self,
        clicked: BrowserTabId,
        scope: CloseScope,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(session) = self.current_session(ctx) else {
            return;
        };
        let mut tabs = self.tabs_to_close(&session, clicked, scope);
        let selected = self.selected_tab(ctx).map(|tab| tab.id);
        self.error = None;
        if let Some(selected) = selected.filter(|selected| tabs.contains(selected)) {
            // Closing the selected tab selects a neighbor and loads its page, so it goes last.
            tabs.retain(|tab| *tab != selected);
            tabs.push(selected);
            if !tabs.contains(&clicked) {
                self.handle_browser_action(&BrowserAction::SelectTab(clicked), ctx);
            }
        }
        self.closing = tabs.into();
        self.close_queued_tabs(ctx);
    }

    fn close_queued_tabs(&mut self, ctx: &mut ViewContext<Self>) {
        while !self.coordinator.as_ref(ctx).is_saving_metadata()
            && let Some(tab) = self.closing.pop_front()
        {
            if self.find_tab(tab, ctx).is_some() {
                self.handle_browser_action(&BrowserAction::CloseTab(tab), ctx);
            }
        }
    }

    fn can_restore(&self) -> bool {
        self.closed.iter().any(|(owner, _)| *owner == self.owner)
    }

    fn restore_tab(&mut self, ctx: &mut ViewContext<Self>) {
        let last = self
            .closed
            .iter()
            .rposition(|(owner, _)| *owner == self.owner);
        if let Some(index) = last {
            let (owner, url) = self.closed.remove(index);
            self.open_tab(owner, &url, ctx);
        }
    }

    fn navigate(
        &mut self,
        tab: BrowserTabId,
        action: BrowserNavigationAction,
        ctx: &mut ViewContext<Self>,
    ) {
        if self.coordinator.as_ref(ctx).native_page(tab, ctx).is_none() {
            if action == BrowserNavigationAction::Reload {
                self.ensure_native_page(tab, true, ctx);
            }
            ctx.notify();
            return;
        }
        let result = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.control_project_navigation_as_user(tab, action, ctx)
        });
        self.error = result.err();
        ctx.notify();
    }

    fn take_control(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        let result = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.take_tab_control(tab, ctx)
        });
        self.error = result.err();
        ctx.notify();
    }

    fn return_control(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        let result = self.coordinator.update(ctx, |coordinator, ctx| {
            coordinator.return_tab_control(tab, ctx)
        });
        self.error = result.err();
        ctx.notify();
    }

    /// An agent holding the write lease keeps the page to itself until the user takes control.
    fn agent_controls(&self, tab: BrowserTabId, app: &AppContext) -> bool {
        self.coordinator
            .as_ref(app)
            .model()
            .is_ok_and(|model| model.has_agent_lease(tab))
    }

    /// Pages of the manual group are always the user's. In an agent's group the user must take
    /// control and wait for the agent's issued commands to drain.
    fn input_allowed(&self, tab: BrowserTabId, app: &AppContext) -> bool {
        !self.agent_controls(tab, app)
            && (self.owner.terminal_session_id.is_none()
                || self.coordinator.as_ref(app).human_input_allowed(tab))
    }

    fn open_dev_tools(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(tab) = self.selected_tab(ctx) else {
            return;
        };
        if !self.input_allowed(tab.id, ctx) {
            self.error = Some("Assuma o controle da aba antes de inspecioná-la.".to_owned());
            ctx.notify();
            return;
        }
        let page = self.coordinator.as_ref(ctx).native_page(tab.id, ctx);
        self.error = match page {
            Some((_, page)) => page.open_dev_tools().err().map(|error| error.to_string()),
            None => Some("A página ainda não foi criada.".to_owned()),
        };
        ctx.notify();
    }

    /// Operations that write browser metadata; they cannot overlap in the coordinator.
    fn writes_metadata(action: &BrowserAction) -> bool {
        match action {
            BrowserAction::NewTab
            | BrowserAction::SelectTab(_)
            | BrowserAction::CloseTab(_)
            | BrowserAction::ReloadTab(_)
            | BrowserAction::DuplicateTab(_)
            | BrowserAction::PinTab(..)
            | BrowserAction::RestoreTab
            | BrowserAction::Navigate(_)
            | BrowserAction::SubmitAddress => true,
            BrowserAction::SelectGroup(_)
            | BrowserAction::OpenTabMenu(_)
            | BrowserAction::MuteTab(..)
            | BrowserAction::CopyAddress(_)
            | BrowserAction::OpenTabExternal(_)
            | BrowserAction::CloseTabs(..)
            | BrowserAction::TakeControl(_)
            | BrowserAction::ReturnControl(_)
            | BrowserAction::OpenDevTools
            | BrowserAction::OpenExternal
            | BrowserAction::ToggleMenu
            | BrowserAction::CloseMenu
            | BrowserAction::PagePressed
            | BrowserAction::FocusAddress
            | BrowserAction::TogglePicker
            | BrowserAction::ShowTabToAgent(_)
            | BrowserAction::ToggleExtension(_)
            | BrowserAction::ToggleResponsive
            | BrowserAction::ToggleResponsiveMenu
            | BrowserAction::CloseResponsiveMenu
            | BrowserAction::ResponsivePreset(_)
            | BrowserAction::RotateResponsive
            | BrowserAction::ResponsiveDpr(_)
            | BrowserAction::ResponsiveWidth(_)
            | BrowserAction::ResponsiveQuick(_)
            | BrowserAction::ToggleResponsiveQuickMenu
            | BrowserAction::CloseResponsiveQuickMenu
            | BrowserAction::ResponsiveOff
            | BrowserAction::SplitWith(_)
            | BrowserAction::Unsplit(_)
            | BrowserAction::TabDragged { .. }
            | BrowserAction::TabDropped(_)
            | BrowserAction::ResizeSplit { .. }
            | BrowserAction::FocusSplitPage(_) => false,
        }
    }

    fn handle_browser_action(&mut self, action: &BrowserAction, ctx: &mut ViewContext<Self>) {
        if Self::writes_metadata(action) {
            if self.coordinator.as_ref(ctx).is_saving_metadata() {
                self.queued = Some(action.clone());
                return;
            }
            self.error = None;
        }
        match action {
            BrowserAction::NewTab => self.open_tab(self.owner, "about:blank", ctx),
            BrowserAction::SelectTab(tab) => self.select_tab(*tab, ctx),
            BrowserAction::CloseTab(tab) => {
                let anchor = self
                    .panels
                    .get(tab)
                    .map(|panel| panel.anchor)
                    .filter(|_| self.orphaned_panel(ctx) != Some(*tab));
                let was_selected = self
                    .selected_tab(ctx)
                    .is_some_and(|selected| selected.id == *tab);
                self.close_tab(*tab, ctx);
                if let Some(anchor) = anchor
                    && was_selected
                {
                    self.queued = Some(BrowserAction::SelectTab(anchor));
                }
            }
            BrowserAction::SelectGroup(owner) => {
                self.owner = *owner;
                self.sync_omnibox(ctx);
                self.on_coordinator_changed(ctx);
            }
            BrowserAction::OpenTabMenu(tab) => {
                self.tab_menu = Some(*tab);
                ctx.notify();
            }
            BrowserAction::ReloadTab(tab) => {
                self.navigate(*tab, BrowserNavigationAction::Reload, ctx)
            }
            BrowserAction::DuplicateTab(tab) => {
                if let Some((owner, stored)) = self.find_tab(*tab, ctx) {
                    self.open_tab(owner, stored.url.as_str(), ctx);
                }
            }
            BrowserAction::PinTab(tab, pinned) => {
                let pending = self.coordinator.update(ctx, |coordinator, ctx| {
                    coordinator.pin_project_tab(*tab, *pinned, ctx)
                });
                self.await_metadata(pending, |_| {}, ctx);
            }
            BrowserAction::MuteTab(tab, muted) => {
                let result = self.coordinator.update(ctx, |coordinator, ctx| {
                    coordinator.set_tab_muted(*tab, *muted, ctx)
                });
                self.error = result.err();
                ctx.notify();
            }
            BrowserAction::CopyAddress(tab) => {
                if let Some((_, stored)) = self.find_tab(*tab, ctx) {
                    ctx.clipboard()
                        .write(ClipboardContent::plain_text(stored.url.to_string()));
                }
            }
            BrowserAction::OpenTabExternal(tab) => {
                if let Some((_, stored)) = self.find_tab(*tab, ctx) {
                    ctx.open_url(stored.url.as_str());
                }
            }
            BrowserAction::CloseTabs(tab, scope) => self.close_tabs(*tab, *scope, ctx),
            BrowserAction::RestoreTab => self.restore_tab(ctx),
            BrowserAction::Navigate(action) => {
                if let Some(tab) = self.selected_tab(ctx) {
                    self.navigate(tab.id, *action, ctx);
                }
            }
            BrowserAction::SubmitAddress => self.submit_address(ctx),
            BrowserAction::TakeControl(tab) => self.take_control(*tab, ctx),
            BrowserAction::ReturnControl(tab) => self.return_control(*tab, ctx),
            BrowserAction::OpenDevTools => self.open_dev_tools(ctx),
            BrowserAction::OpenExternal => {
                if let Some((_, url)) = self.displayed(ctx)
                    && !url.is_empty()
                {
                    ctx.open_url(&url);
                }
            }
            BrowserAction::ToggleMenu => {
                self.menu_open = !self.menu_open;
                ctx.notify();
            }
            BrowserAction::CloseMenu => {
                self.menu_open = false;
                self.tab_menu = None;
                ctx.notify();
            }
            BrowserAction::FocusAddress => {
                self.content_focused = false;
                ctx.focus(&self.omnibox);
                ctx.notify();
            }
            BrowserAction::TogglePicker => self.toggle_picker(ctx),
            BrowserAction::ShowTabToAgent(tab) => self.show_tab_to_agent(*tab, ctx),
            BrowserAction::ToggleExtension(index) => self.toggle_extension(*index, ctx),
            BrowserAction::ToggleResponsive
            | BrowserAction::ToggleResponsiveMenu
            | BrowserAction::CloseResponsiveMenu
            | BrowserAction::ResponsivePreset(_)
            | BrowserAction::RotateResponsive
            | BrowserAction::ResponsiveDpr(_)
            | BrowserAction::ResponsiveWidth(_)
            | BrowserAction::ResponsiveQuick(_)
            | BrowserAction::ToggleResponsiveQuickMenu
            | BrowserAction::CloseResponsiveQuickMenu
            | BrowserAction::ResponsiveOff => self.handle_responsive_action(action, ctx),
            BrowserAction::SplitWith(_)
            | BrowserAction::Unsplit(_)
            | BrowserAction::TabDragged { .. }
            | BrowserAction::TabDropped(_)
            | BrowserAction::ResizeSplit { .. }
            | BrowserAction::FocusSplitPage(_) => self.handle_split_action(action, ctx),
            BrowserAction::PagePressed => {
                self.content_focused = true;
                ctx.focus_self();
                ctx.emit(PaneEvent::FocusSelf);
            }
        }
    }

    pub(crate) fn focus(&mut self, ctx: &mut ViewContext<Self>) {
        if self.content_focused {
            ctx.focus_self();
        } else {
            ctx.focus(&self.omnibox);
        }
        self.ensure_selected_page(false, ctx);
    }

    fn header(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let current = self.current_session(app);
        let selected = self.selected_tab(app);
        let mut column = Flex::column().with_main_axis_size(MainAxisSize::Min);
        column.add_child(self.tab_strip(
            appearance,
            theme,
            current.as_ref(),
            selected.as_ref(),
            app,
        ));
        column.add_child(self.address_bar(appearance, theme, selected.as_ref(), app));
        if let Some(chrome) = self.responsive_chrome(appearance, theme, app) {
            column.add_child(chrome);
        }
        if let Some(tab) = &selected
            && let Ok(model) = self.coordinator.as_ref(app).model()
        {
            // User navigation always takes control, so the hand-back only matters in an agent's group.
            let agent_group = self.owner.terminal_session_id.is_some();
            if agent_group && model.is_human_controlled(tab.id) {
                column.add_child(self.control_banner(appearance, theme, tab.id, true));
            } else if model.has_agent_lease(tab.id) {
                column.add_child(self.control_banner(appearance, theme, tab.id, false));
            }
        }
        if selected.as_ref().is_some_and(|tab| self.is_picking(tab.id)) {
            column.add_child(self.picker_banner(appearance, theme));
        }
        if let Some(error) = &self.error {
            column.add_child(self.banner(appearance, theme, error));
        }
        column.finish()
    }

    fn strip(theme: &WarpTheme, height: f32, content: Box<dyn Element>) -> Box<dyn Element> {
        ConstrainedBox::new(
            Container::new(content)
                .with_background(theme.surface_1())
                .with_padding_left(8.)
                .with_padding_right(8.)
                .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
                .finish(),
        )
        .with_height(height)
        .finish()
    }

    /// Tab groups for the overflow menu: the user's own first, then one per agent terminal.
    fn tab_groups(&self, app: &AppContext) -> Vec<TabGroup> {
        let sessions = self.sessions(app);
        let manual = self.manual_group();
        let owners = std::iter::once(manual).chain(
            sessions
                .iter()
                .map(|session| session.owner)
                .filter(|owner| *owner != manual),
        );
        let groups: Vec<_> = owners
            .map(|owner| TabGroup {
                label: group_label(owner),
                tabs: sessions
                    .iter()
                    .find(|session| session.owner == owner)
                    .map_or(0, |session| session.tabs.len()),
                owner,
                active: owner == self.owner,
            })
            .collect();
        if groups.len() > 1 { groups } else { Vec::new() }
    }

    fn manual_group(&self) -> SessionOwner {
        SessionOwner {
            project_id: self.project,
            terminal_session_id: None,
        }
    }

    fn tab_strip(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        session: Option<&StoredSession>,
        selected: Option<&StoredTab>,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.);
        // Without it, the user's own tabs would seem gone while an agent's group is shown.
        if self.owner != self.manual_group() {
            row.add_child(icon_button(
                theme,
                ("leave-agent-group", 0),
                Icon::Terminal,
                24.,
                true,
                BrowserAction::SelectGroup(self.manual_group()),
            ));
        }
        if let Some(session) = session {
            let chip = |id: BrowserTabId| {
                let (index, tab) = session
                    .tabs
                    .iter()
                    .enumerate()
                    .find(|(_, tab)| tab.id == id)?;
                let active = selected.is_some_and(|selected| selected.id == id);
                let dragging = super::view_split::is_tab_dragging(id);
                let chip = super::view_split::draggable_tab(
                    id,
                    browser_tab(
                        appearance,
                        theme,
                        TabChip {
                            index: index as u64,
                            id,
                            title: self.tab_title(tab),
                            active,
                            dragging,
                            pinned: tab.pinned,
                            muted: self.coordinator.as_ref(app).is_tab_muted(id),
                        },
                    ),
                    browser_tab_ghost(appearance, theme, self.tab_title(tab)),
                );
                if self.tab_menu != Some(id) {
                    return Some(chip);
                }
                let mut anchor = Stack::new().with_child(chip);
                anchor.add_positioned_overlay_child(
                    super::view_menu::tab_menu(
                        appearance,
                        theme,
                        self.tab_menu_state(session, tab, selected, app),
                    ),
                    OffsetPositioning::offset_from_parent(
                        vec2f(0., 4.),
                        ParentOffsetBounds::WindowByPosition,
                        ParentAnchor::BottomLeft,
                        ChildAnchor::TopLeft,
                    ),
                );
                Some(anchor.finish())
            };
            let ids: Vec<_> = session.tabs.iter().map(|tab| tab.id).collect();
            for item in super::split::strip_items(&ids, &self.splits) {
                match item {
                    StripItem::Single(id) => {
                        if let Some(chip) = chip(id) {
                            row.add_child(Shrinkable::new(1., chip).finish());
                        }
                    }
                    StripItem::Pair(pair) => {
                        if let (Some(left), Some(right)) = (chip(pair.left), chip(pair.right)) {
                            row.add_child(
                                Shrinkable::new(
                                    2.,
                                    super::view_split::pair_chip(theme, left, right, pair.left),
                                )
                                .finish(),
                            );
                        }
                    }
                }
            }
        }
        row.add_child(icon_button(
            theme,
            ("new-tab", 0),
            Icon::Plus,
            24.,
            true,
            BrowserAction::NewTab,
        ));
        Self::strip(theme, TAB_STRIP_HEIGHT, row.finish())
    }

    fn tab_menu_state(
        &self,
        session: &StoredSession,
        tab: &StoredTab,
        selected: Option<&StoredTab>,
        app: &AppContext,
    ) -> TabMenuState {
        let is_panel = self.panels.contains_key(&tab.id);
        let split = if self.splits.pair_of(tab.id).is_some() {
            TabSplit::Paired
        } else if selected.is_some_and(|selected| {
            selected.id != tab.id && self.splits.pair_of(selected.id).is_none()
        }) {
            TabSplit::WithSelected
        } else {
            TabSplit::Unavailable
        };
        // A panel closes with its page, so keeping only the panel would keep nothing.
        let closes = |scope| !is_panel && !self.tabs_to_close(session, tab.id, scope).is_empty();
        TabMenuState {
            tab: tab.id,
            has_address: self.has_address(tab),
            is_panel,
            pinned: tab.pinned,
            muted: self.coordinator.as_ref(app).is_tab_muted(tab.id),
            split,
            has_others: closes(CloseScope::Others),
            has_right: closes(CloseScope::ToRight),
            can_restore: self.can_restore(),
        }
    }

    fn address_bar(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        selected: Option<&StoredTab>,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let has_tab = selected.is_some();
        let history = selected
            .and_then(|tab| {
                self.coordinator
                    .as_ref(app)
                    .native_navigation_state(tab.id, app)
            })
            .and_then(|state| state.as_ref().ok());
        let can_go_back = history.is_some_and(|state| state.can_go_back);
        let can_go_forward = history.is_some_and(|state| state.can_go_forward);
        let scheme_icon = match selected.map(|tab| tab.url.scheme()) {
            Some("https") => Icon::Lock,
            Some(_) => Icon::Globe,
            None => Icon::Search,
        };
        let focused = self.omnibox.is_focused(app);
        let pill_border = if focused {
            theme.accent()
        } else {
            theme.outline()
        };
        let omnibox = Container::new(
            Flex::row()
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(8.)
                .with_child(sized_icon(
                    scheme_icon,
                    theme.sub_text_color(theme.background()),
                    14.,
                ))
                .with_child(
                    Expanded::new(
                        1.,
                        if focused || selected.is_none() {
                            Container::new(ChildView::new(&self.omnibox).finish())
                                .with_padding_top(OMNIBOX_TEXT_TOP)
                                .finish()
                        } else {
                            self.formatted_address(appearance, theme, selected)
                        },
                    )
                    .finish(),
                )
                .with_children(selected.map(|tab| {
                    Text::new_inline(
                        format!("{}%", (tab.zoom * 100.).round()),
                        appearance.ui_font_family(),
                        11.,
                    )
                    .with_color(theme.hint_text_color(theme.background()).into())
                    .soft_wrap(false)
                    .finish()
                }))
                .finish(),
        )
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(pill_border))
        .with_corner_radius(radius(OMNIBOX_HEIGHT / 2.))
        .with_padding_left(10.)
        .with_padding_right(10.)
        .finish();
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(4.);
        for (key, icon, enabled, action) in [
            (
                "back",
                Icon::ArrowLeft,
                can_go_back,
                BrowserNavigationAction::Back,
            ),
            (
                "forward",
                Icon::ArrowRight,
                can_go_forward,
                BrowserNavigationAction::Forward,
            ),
            (
                "reload",
                Icon::Refresh,
                has_tab,
                BrowserNavigationAction::Reload,
            ),
        ] {
            row.add_child(icon_button(
                theme,
                (key, 0),
                icon,
                28.,
                enabled,
                BrowserAction::Navigate(action),
            ));
        }
        row.add_child(
            Expanded::new(
                1.,
                ConstrainedBox::new(omnibox)
                    .with_height(OMNIBOX_HEIGHT)
                    .finish(),
            )
            .finish(),
        );
        let responsive_on = selected.is_some_and(|tab| self.responsive_state(tab.id).enabled);
        if has_tab {
            let state = selected
                .map(|tab| self.responsive_state(tab.id))
                .unwrap_or_default();
            row.add_child(super::view_responsive::toolbar_toggle(
                appearance,
                theme,
                &state,
                responsive_on,
                self.responsive_quick_open,
            ));
        }
        let picker = icon_button(
            theme,
            ("picker", 0),
            Icon::CursorSelect,
            28.,
            has_tab,
            BrowserAction::TogglePicker,
        );
        row.add_child(if selected.is_some_and(|tab| self.is_picking(tab.id)) {
            Container::new(picker)
                .with_background(theme.accent().with_opacity(25))
                .with_corner_radius(radius(4.))
                .finish()
        } else {
            picker
        });
        for (index, extension) in self.extensions.iter().enumerate() {
            let open = selected
                .and_then(|tab| self.panel_beside(tab.id, extension))
                .is_some();
            row.add_child(extension_button(theme, index, extension, has_tab, open));
        }
        let menu_button = icon_button(
            theme,
            ("menu", 0),
            Icon::DotsHorizontal,
            28.,
            true,
            BrowserAction::ToggleMenu,
        );
        let menu_button = if self.menu_open {
            Container::new(menu_button)
                .with_background(fg_overlay(theme, 10))
                .with_corner_radius(radius(4.))
                .finish()
        } else {
            menu_button
        };
        let mut anchor = Stack::new().with_child(menu_button);
        if self.menu_open {
            anchor.add_positioned_overlay_child(
                super::view_menu::browser_menu(
                    appearance,
                    theme,
                    super::view_menu::MenuState {
                        can_inspect: selected.is_some_and(|tab| self.input_allowed(tab.id, app)),
                        can_open_external: selected
                            .is_some_and(|tab| tab.url.as_str() != "about:blank"),
                        can_restore: self.can_restore(),
                        responsive: has_tab.then_some(responsive_on),
                        split: self.split_menu(selected, app),
                        groups: self.tab_groups(app),
                    },
                ),
                OffsetPositioning::offset_from_parent(
                    vec2f(0., 6.),
                    ParentOffsetBounds::WindowByPosition,
                    ParentAnchor::BottomRight,
                    ChildAnchor::TopRight,
                ),
            );
        }
        row.add_child(anchor.finish());
        Self::strip(theme, ADDRESS_BAR_HEIGHT, row.finish())
    }

    /// The address as the artboard shows it: scheme and path muted, host emphasized. Clicking it
    /// switches to the editable field.
    fn formatted_address(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        selected: Option<&StoredTab>,
    ) -> Box<dyn Element> {
        let background = theme.background();
        let hint = theme.hint_text_color(background);
        let main = theme.main_text_color(background);
        let mut row = Flex::row().with_cross_axis_alignment(CrossAxisAlignment::Center);
        if let Some(tab) = selected
            && tab.url.as_str() != "about:blank"
        {
            let url = &tab.url;
            let host = match (url.host_str(), url.port()) {
                (Some(host), Some(port)) => format!("{host}:{port}"),
                (Some(host), None) => host.to_owned(),
                (None, _) => String::new(),
            };
            let rest = &url.as_str()[url[..url::Position::BeforePath].len()..];
            for (text, color) in [
                (format!("{}://", url.scheme()), hint),
                (host, main),
                (rest.to_owned(), hint),
            ] {
                row.add_child(
                    Text::new_inline(text, appearance.ui_font_family(), 12.)
                        .with_color(color.into())
                        .soft_wrap(false)
                        .finish(),
                );
            }
        }
        let content =
            Shrinkable::new(1., warpui::elements::Clipped::new(row.finish()).finish()).finish();
        Hoverable::new(mouse_state("address", 0), move |_| {
            Container::new(content)
                .with_padding_top(OMNIBOX_TEXT_TOP)
                .finish()
        })
        .with_cursor(Cursor::IBeam)
        .on_click(|ctx, _, _| dispatch(ctx, BrowserAction::FocusAddress))
        .finish()
    }

    fn control_banner(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        tab: BrowserTabId,
        human: bool,
    ) -> Box<dyn Element> {
        let notice = if human {
            Notice {
                icon: Icon::User,
                message: "Você está no controle desta aba",
                label: "Devolver ao agente",
                action: BrowserAction::ReturnControl(tab),
                tone: Fill::Solid(ColorU::new(0xE5, 0xA0, 0x1A, 0xFF)),
            }
        } else {
            Notice {
                icon: Icon::Agent,
                message: "Um agente controla esta aba",
                label: "Assumir controle",
                action: BrowserAction::TakeControl(tab),
                tone: theme.accent(),
            }
        };
        notice_strip(appearance, theme, notice)
    }

    fn picker_banner(&self, appearance: &Appearance, theme: &WarpTheme) -> Box<dyn Element> {
        let message = if self.owner.terminal_session_id.is_some() {
            "Clique no que quer mostrar ao agente desta aba · Shift+clique escolhe vários · Esc sai"
        } else {
            "Clique no que quer mostrar ao Claude do projeto · Shift+clique escolhe vários · Esc sai"
        };
        let notice = Notice {
            icon: Icon::CursorSelect,
            message,
            label: "Cancelar",
            action: BrowserAction::TogglePicker,
            tone: theme.accent(),
        };
        notice_strip(appearance, theme, notice)
    }

    fn banner(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        message: &str,
    ) -> Box<dyn Element> {
        ConstrainedBox::new(
            Container::new(
                Flex::row()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(10.)
                    .with_child(sized_icon(Icon::Refresh, theme.accent(), 14.))
                    .with_child(
                        Shrinkable::new(
                            1.,
                            Text::new_inline(message.to_owned(), appearance.ui_font_family(), 12.)
                                .with_color(theme.main_text_color(theme.surface_1()).into())
                                .soft_wrap(false)
                                .with_clip(ClipConfig::ellipsis())
                                .finish(),
                        )
                        .finish(),
                    )
                    .finish(),
            )
            .with_background(theme.surface_1())
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
        )
        .with_height(32.)
        .finish()
    }

    /// Typing in the address bar needs Win32 focus back from the web content.
    fn return_keyboard_to_host(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(tab) = self.selected_tab(ctx) else {
            return;
        };
        if let Some((_, page)) = self.coordinator.as_ref(ctx).native_page(tab.id, ctx)
            && let Err(error) = page.focus_parent()
        {
            log::warn!("Browser host focus failed: {error:#}");
        }
    }

    /// One tab's page, or the placeholder shown until it can be.
    fn tab_page(
        &self,
        selected: Option<StoredTab>,
        position_id: &str,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let page = selected
            .as_ref()
            .and_then(|tab| self.coordinator.as_ref(app).native_page(tab.id, app));
        // Until a page is on screen the area keeps the themed background; leaving it transparent
        // would show whatever the window surface last held there.
        if let Some((_, page)) = &page
            && !page.is_visible()
        {
            return SavePosition::new(
                Container::new(Rect::new().finish())
                    .with_background(theme.background())
                    .finish(),
                position_id,
            )
            .finish();
        }
        if let Some(tab) = &selected
            && let Some((_, page)) = page
        {
            let tab_id = tab.id;
            let surface = BrowserInputSurface::new(page.clone(), Rect::new().finish(), |error| {
                log::warn!("Browser pointer input failed: {error:#}")
            });
            let surface = if self.input_allowed(tab.id, app) {
                surface.with_button_input().on_press(move |ctx, _| {
                    dispatch(ctx, BrowserAction::PagePressed);
                    dispatch(ctx, BrowserAction::FocusSplitPage(tab_id));
                })
            } else {
                surface
            };
            let content = self.responsive_stage(tab.id, page, surface.finish(), app);
            return SavePosition::new(content, position_id).finish();
        }
        let (title, body) = match &selected {
            None => (
                "Este projeto ainda não tem páginas",
                "Digite um endereço ou abra uma nova aba. O login global já vale aqui.".to_owned(),
            ),
            Some(tab) => {
                let failure = self
                    .coordinator
                    .as_ref(app)
                    .native_page_error(tab.id)
                    .map(str::to_owned)
                    .or_else(|| {
                        self.page_error
                            .as_ref()
                            .filter(|(failed, _)| *failed == tab.id)
                            .map(|(_, error)| error.clone())
                    });
                match failure {
                    Some(error) => (
                        "Não foi possível abrir a página",
                        format!("{error} Use Recarregar para tentar de novo."),
                    ),
                    None => (
                        "Iniciando o navegador…",
                        "A página abre sob demanda.".to_owned(),
                    ),
                }
            }
        };
        let text = |label: String, size: f32, color: Fill| {
            Text::new_inline(label, appearance.ui_font_family(), size)
                .with_color(color.into())
                .finish()
        };
        SavePosition::new(
            Container::new(
                Align::new(
                    Flex::column()
                        .with_main_axis_alignment(MainAxisAlignment::Center)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(8.)
                        .with_child(sized_icon(
                            Icon::Globe,
                            theme.sub_text_color(theme.background()),
                            24.,
                        ))
                        .with_child(text(
                            title.to_owned(),
                            14.,
                            theme.main_text_color(theme.background()),
                        ))
                        .with_child(text(body, 12., theme.sub_text_color(theme.background())))
                        .finish(),
                )
                .finish(),
            )
            .with_background(theme.background())
            .finish(),
            position_id,
        )
        .finish()
    }
}

pub(super) fn radius(pixels: f32) -> CornerRadius {
    CornerRadius::with_all(Radius::Pixels(pixels))
}

pub(super) fn sized_icon(icon: Icon, color: Fill, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

pub(super) fn fg_overlay(theme: &WarpTheme, percent: u8) -> Fill {
    theme.foreground().with_opacity(percent)
}

pub(super) fn dispatch(ctx: &mut EventContext, action: BrowserAction) {
    ctx.dispatch_typed_action(action);
}

fn text_button(
    theme: &WarpTheme,
    appearance: &Appearance,
    key: (&'static str, u64),
    label: &str,
    action: BrowserAction,
) -> Box<dyn Element> {
    let border = fg_overlay(theme, 20);
    let hover = fg_overlay(theme, 10);
    let color = theme.main_text_color(theme.surface_1());
    let family = appearance.ui_font_family();
    let label = label.to_owned();
    Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_alignment(MainAxisAlignment::Center)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Text::new_inline(label.clone(), family, 12.)
                            .with_color(color.into())
                            .soft_wrap(false)
                            .finish(),
                    )
                    .finish(),
            )
            .with_height(22.)
            .finish(),
        )
        .with_padding_left(8.)
        .with_padding_right(8.)
        .with_border(Border::all(1.).with_border_fill(border))
        .with_corner_radius(radius(4.));
        if mouse.is_mouse_over_element() {
            body = body.with_background(hover);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
    .finish()
}

/// A strip under the address bar with something the user can do about it.
struct Notice {
    icon: Icon,
    message: &'static str,
    label: &'static str,
    action: BrowserAction,
    tone: Fill,
}

fn notice_strip(appearance: &Appearance, theme: &WarpTheme, notice: Notice) -> Box<dyn Element> {
    let Notice {
        icon,
        message,
        label,
        action,
        tone,
    } = notice;
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(sized_icon(icon, tone, 14.))
        .with_child(
            Expanded::new(
                1.,
                Text::new_inline(message.to_owned(), appearance.ui_font_family(), 12.)
                    .with_color(theme.main_text_color(theme.surface_1()).into())
                    .soft_wrap(false)
                    .with_clip(ClipConfig::ellipsis())
                    .finish(),
            )
            .finish(),
        );
    row.add_child(text_button(theme, appearance, (label, 0), label, action));
    ConstrainedBox::new(
        Container::new(row.finish())
            .with_background(tone.with_opacity(25))
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(tone))
            .finish(),
    )
    .with_height(32.)
    .finish()
}

fn icon_button(
    theme: &WarpTheme,
    key: (&'static str, u64),
    icon: Icon,
    size: f32,
    enabled: bool,
    action: BrowserAction,
) -> Box<dyn Element> {
    let color = if enabled {
        theme.foreground()
    } else {
        fg_overlay(theme, 40)
    };
    let hover_background = fg_overlay(theme, 10);
    let mut button = Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let glyph = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(sized_icon(icon, color, if size >= 28. { 16. } else { 14. }))
            .finish();
        let mut body = Container::new(
            ConstrainedBox::new(glyph)
                .with_width(size)
                .with_height(size)
                .finish(),
        )
        .with_corner_radius(radius(4.));
        if enabled && mouse.is_mouse_over_element() {
            body = body.with_background(hover_background);
        }
        body.finish()
    });
    if enabled {
        button = button
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| dispatch(ctx, action.clone()));
    }
    button.finish()
}

/// Toolbar button with the extension's own icon.
fn extension_button(
    theme: &WarpTheme,
    index: usize,
    extension: &BrowserExtension,
    enabled: bool,
    open: bool,
) -> Box<dyn Element> {
    let glyph = match &extension.icon {
        Some(path) => ConstrainedBox::new(
            Image::new(
                AssetSource::LocalFile {
                    path: path.to_string_lossy().into_owned(),
                    content_version: None,
                },
                CacheOption::BySize,
            )
            .finish(),
        )
        .with_width(16.)
        .with_height(16.)
        .finish(),
        None => sized_icon(Icon::Code2, theme.foreground(), 16.),
    };
    let highlight = fg_overlay(theme, 10);
    let mut button = Hoverable::new(mouse_state("extension", index as u64), move |mouse| {
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::Center)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(glyph)
                    .finish(),
            )
            .with_width(28.)
            .with_height(28.)
            .finish(),
        )
        .with_corner_radius(radius(4.));
        if open || (enabled && mouse.is_mouse_over_element()) {
            body = body.with_background(highlight);
        }
        body.finish()
    });
    if enabled {
        button = button
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| dispatch(ctx, BrowserAction::ToggleExtension(index)));
    }
    button.finish()
}

struct TabChip {
    index: u64,
    id: BrowserTabId,
    title: String,
    active: bool,
    dragging: bool,
    pinned: bool,
    muted: bool,
}

fn browser_tab(appearance: &Appearance, theme: &WarpTheme, chip: TabChip) -> Box<dyn Element> {
    let TabChip {
        index,
        id: tab_id,
        title,
        active,
        dragging,
        pinned,
        muted,
    } = chip;
    let state = mouse_state("tab", index);
    let hovered = !dragging && state.lock().unwrap().is_mouse_over_element();
    let color = if dragging {
        theme.hint_text_color(theme.surface_1())
    } else if active {
        theme.main_text_color(theme.surface_1())
    } else {
        theme.sub_text_color(theme.surface_1())
    };
    let leading = if pinned { Icon::PinFilled } else { Icon::Globe };
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.)
        .with_child(sized_icon(leading, color, 12.))
        .with_child(
            Expanded::new(
                1.,
                Text::new_inline(title, appearance.ui_font_family(), 12.)
                    .with_color(color.into())
                    .soft_wrap(false)
                    .with_clip(ClipConfig::ellipsis())
                    .finish(),
            )
            .finish(),
        );
    if muted {
        row.add_child(sized_icon(Icon::VolumeX, color, 12.));
    }
    // Like the project tabs: the close button only shows on the selected or hovered tab. A pinned
    // tab has none, so a stray click cannot close it.
    if (active || hovered) && !dragging && !pinned {
        row.add_child(icon_button(
            theme,
            ("close-tab", index),
            Icon::X,
            16.,
            true,
            BrowserAction::CloseTab(tab_id),
        ));
    }
    let (background, border) = if dragging {
        (None, fg_overlay(theme, 10))
    } else if active {
        (Some(fg_overlay(theme, 10)), fg_overlay(theme, 20))
    } else if hovered {
        (Some(fg_overlay(theme, 5)), fg_overlay(theme, 15))
    } else {
        (None, Fill::Solid(ColorU::transparent_black()))
    };
    let mut body = Container::new(
        ConstrainedBox::new(row.finish())
            .with_height(TAB_HEIGHT - 2.)
            .finish(),
    )
    .with_padding_left(10.)
    .with_padding_right(4.)
    .with_corner_radius(radius(4.))
    .with_border(Border::all(1.).with_border_fill(border));
    if let Some(background) = background {
        body = body.with_background(background);
    }
    let body = ConstrainedBox::new(body.finish())
        .with_min_width(TAB_MIN_WIDTH)
        .with_max_width(if active { ACTIVE_TAB_WIDTH } else { TAB_WIDTH })
        .finish();
    Hoverable::new(state, |_| body)
        .with_cursor(Cursor::PointingHand)
        .with_defer_events_to_children()
        .on_click(move |ctx, _, _| dispatch(ctx, BrowserAction::SelectTab(tab_id)))
        .on_right_click(move |ctx, _, _| dispatch(ctx, BrowserAction::OpenTabMenu(tab_id)))
        .finish()
}

/// The copy of a tab that follows the cursor while it is dragged; opaque so it stays readable over
/// the page.
fn browser_tab_ghost(
    appearance: &Appearance,
    theme: &WarpTheme,
    title: String,
) -> Box<dyn Element> {
    let background = theme.surface_2();
    let color = theme.main_text_color(background);
    ConstrainedBox::new(
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(6.)
                .with_child(sized_icon(Icon::Globe, color, 12.))
                .with_child(
                    Expanded::new(
                        1.,
                        Text::new_inline(title, appearance.ui_font_family(), 12.)
                            .with_color(color.into())
                            .soft_wrap(false)
                            .with_clip(ClipConfig::ellipsis())
                            .finish(),
                    )
                    .finish(),
                )
                .finish(),
        )
        .with_background(background)
        .with_border(Border::all(1.).with_border_fill(theme.accent()))
        .with_corner_radius(radius(4.))
        .with_padding_left(10.)
        .with_padding_right(10.)
        .finish(),
    )
    .with_width(TAB_WIDTH)
    .with_height(TAB_HEIGHT - 2.)
    .finish()
}

/// Error and blank pages title themselves after the host, which makes every tab of one dev server
/// look the same; the address tells them apart.
fn tab_title(tab: &StoredTab) -> String {
    let url = &tab.url;
    let Some(host) = url.host_str() else {
        return if tab.title.is_empty() {
            "Nova aba".to_owned()
        } else {
            tab.title.clone()
        };
    };
    if !tab.title.is_empty() && tab.title != host {
        return tab.title.clone();
    }
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let path = url.path().trim_end_matches('/');
    format!("{host}{port}{path}")
}

fn group_label(owner: SessionOwner) -> String {
    match owner.terminal_session_id {
        None => "Manual".to_owned(),
        Some(id) => format!("Terminal · {}", &id.to_string()[..8]),
    }
}

impl Entity for BrowserView {
    type Event = PaneEvent;
}

impl View for BrowserView {
    fn ui_name() -> &'static str {
        "BrowserView"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        RENDERING_VIEW.with(|view| view.set(Some(self.view_id)));
        Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(self.header(app))
            .with_child(Expanded::new(1., self.page_area(app)).finish())
            .finish()
    }
}

impl TypedActionView for BrowserView {
    type Action = BrowserAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        self.handle_browser_action(action, ctx);
    }
}

impl BackingView for BrowserView {
    type PaneHeaderOverflowMenuAction = BrowserAction;
    type CustomAction = BrowserAction;
    type AssociatedData = ();

    fn handle_pane_header_overflow_menu_action(
        &mut self,
        action: &BrowserAction,
        ctx: &mut ViewContext<Self>,
    ) {
        self.handle_browser_action(action, ctx);
    }

    fn handle_custom_action(&mut self, action: &BrowserAction, ctx: &mut ViewContext<Self>) {
        self.handle_browser_action(action, ctx);
    }

    fn close(&mut self, ctx: &mut ViewContext<Self>) {
        ctx.emit(PaneEvent::Close);
    }

    fn focus_contents(&mut self, ctx: &mut ViewContext<Self>) {
        self.focus(ctx);
    }

    fn set_focus_handle(&mut self, _: PaneFocusHandle, _: &mut ViewContext<Self>) {}

    fn should_render_header(&self, _: &AppContext) -> bool {
        false
    }

    fn render_header_content(&self, _: &HeaderRenderContext<'_>, _: &AppContext) -> HeaderContent {
        HeaderContent::simple("Navegador")
    }
}

/// Orders visibility changes so pages are shown before others are hidden. Hiding first would leave
/// the content area without a page for at least one composed frame, which reads as a flash.
fn shown_first<T>(mut pages: Vec<(T, bool)>) -> Vec<(T, bool)> {
    pages.sort_by_key(|(_, visible)| !visible);
    pages
}

#[path = "view_picker.rs"]
mod show;

#[path = "view_modes.rs"]
mod modes;
pub(crate) use modes::init;

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
