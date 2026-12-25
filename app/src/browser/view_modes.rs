//! Responsive mode and split view wiring of the browser pane.

use std::collections::HashSet;
use std::rc::Rc;

use pathfinder_geometry::vector::vec2f;
use project_browser::{BrowserTabId, StoredTab};
use warp_core::ui::theme::WarpTheme;
use warpui::elements::{Container, Element, Flex, ParentElement, SavePosition, Stack};
use warpui::geometry::rect::RectF;
use warpui::keymap::EditableBinding;
use warpui::windowing::winit::browser::BrowserPage;
use warpui::{AppContext, SingletonEntity, ViewContext, ViewHandle};

use super::super::responsive::{self, ResponsiveState};
use super::super::split::{self, Side, SplitPair, drop_zone, ratio_at};
use super::super::view_menu::SplitMenu;
use super::super::view_responsive::{self, DeviceBarInputs, FitStage};
use super::super::view_split;
use super::{BrowserAction, BrowserView, RequestedTab};
use crate::appearance::Appearance;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions, TextOptions};

/// Other tabs offered by the overflow menu's "Dividir com" entries.
const SPLIT_MENU_CANDIDATES: usize = 5;

pub(crate) fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;

    app.register_editable_bindings([EditableBinding::new(
        "browser:toggle_responsive_mode",
        "Alternar modo responsivo do navegador",
        BrowserAction::ToggleResponsive,
    )
    .with_context_predicate(id!("BrowserView"))
    .with_mac_key_binding("cmd-shift-M")
    .with_linux_or_windows_key_binding("ctrl-shift-M")]);
    app.register_editable_bindings([
        EditableBinding::new(
            "browser:view_as_phone",
            "Ver como celular",
            BrowserAction::ResponsiveQuick(responsive::PHONE_PRESET),
        )
        .with_context_predicate(id!("BrowserView")),
        EditableBinding::new(
            "browser:view_as_tablet",
            "Ver como tablet",
            BrowserAction::ResponsiveQuick(responsive::TABLET_PRESET),
        )
        .with_context_predicate(id!("BrowserView")),
        EditableBinding::new(
            "browser:view_as_desktop",
            "Ver como desktop",
            BrowserAction::ResponsiveQuick(responsive::DESKTOP_PRESET),
        )
        .with_context_predicate(id!("BrowserView")),
        EditableBinding::new(
            "browser:show_element_to_agent",
            "Mostrar um elemento da página ao Claude",
            BrowserAction::TogglePicker,
        )
        .with_context_predicate(id!("BrowserView")),
    ]);
}

impl BrowserView {
    pub(super) fn responsive_input(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let text = TextOptions::ui_text(Some(11.), Appearance::as_ref(ctx));
        let editor = ctx.add_typed_action_view(|ctx| {
            EditorView::single_line(
                SingleLineEditorOptions {
                    text,
                    select_all_on_focus: true,
                    ..Default::default()
                },
                ctx,
            )
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Enter | EditorEvent::Blurred => me.commit_responsive_inputs(ctx),
            EditorEvent::Escape => me.sync_responsive_inputs(ctx),
            EditorEvent::Focused => {
                me.content_focused = false;
                me.return_keyboard_to_host(ctx);
                ctx.notify();
            }
            _ => {}
        });
        editor
    }

    pub(super) fn responsive_state(&self, tab: BrowserTabId) -> ResponsiveState {
        self.responsive
            .get(&tab)
            .copied()
            .unwrap_or(ResponsiveState {
                enabled: false,
                ..self.last_responsive
            })
    }

    /// The selected tab and its settings, while responsive mode is on for it.
    fn selected_responsive(&self, app: &AppContext) -> Option<(BrowserTabId, ResponsiveState)> {
        let tab = self.selected_tab(app)?.id;
        let state = self.responsive_state(tab);
        state.enabled.then_some((tab, state))
    }

    pub(super) fn handle_responsive_action(
        &mut self,
        action: &BrowserAction,
        ctx: &mut ViewContext<Self>,
    ) {
        match action {
            BrowserAction::ToggleResponsive => self.toggle_responsive(ctx),
            BrowserAction::ToggleResponsiveMenu => {
                self.responsive_menu_open = !self.responsive_menu_open;
            }
            BrowserAction::CloseResponsiveMenu => self.responsive_menu_open = false,
            BrowserAction::ResponsivePreset(preset) => {
                self.update_responsive(|state| state.apply_preset(*preset), ctx)
            }
            BrowserAction::RotateResponsive => self.update_responsive(ResponsiveState::rotate, ctx),
            BrowserAction::ResponsiveDpr(dpr) => {
                self.update_responsive(|state| state.set_dpr(*dpr), ctx)
            }
            BrowserAction::ResponsiveWidth(width) => {
                self.update_responsive(|state| state.set_width(*width), ctx)
            }
            BrowserAction::ResponsiveQuick(preset) => {
                self.update_responsive(|state| state.apply_preset(Some(*preset)), ctx);
                self.set_responsive_enabled(true, ctx);
            }
            BrowserAction::ToggleResponsiveQuickMenu => {
                self.responsive_quick_open = !self.responsive_quick_open;
            }
            BrowserAction::CloseResponsiveQuickMenu => self.responsive_quick_open = false,
            BrowserAction::ResponsiveOff => self.set_responsive_enabled(false, ctx),
            BrowserAction::NewTab
            | BrowserAction::OpenTabMenu(_)
            | BrowserAction::ReloadTab(_)
            | BrowserAction::DuplicateTab(_)
            | BrowserAction::PinTab(..)
            | BrowserAction::MuteTab(..)
            | BrowserAction::CopyAddress(_)
            | BrowserAction::OpenTabExternal(_)
            | BrowserAction::CloseTabs(..)
            | BrowserAction::RestoreTab
            | BrowserAction::SelectTab(_)
            | BrowserAction::CloseTab(_)
            | BrowserAction::SelectGroup(_)
            | BrowserAction::Navigate(_)
            | BrowserAction::TakeControl(_)
            | BrowserAction::ReturnControl(_)
            | BrowserAction::OpenDevTools
            | BrowserAction::OpenExternal
            | BrowserAction::ToggleMenu
            | BrowserAction::CloseMenu
            | BrowserAction::SubmitAddress
            | BrowserAction::PagePressed
            | BrowserAction::FocusAddress
            | BrowserAction::TogglePicker
            | BrowserAction::ShowTabToAgent(_)
            | BrowserAction::ToggleExtension(_)
            | BrowserAction::SplitWith(_)
            | BrowserAction::Unsplit(_)
            | BrowserAction::TabDragged { .. }
            | BrowserAction::TabDropped(_)
            | BrowserAction::ResizeSplit { .. }
            | BrowserAction::FocusSplitPage(_) => {}
        }
        ctx.notify();
    }

    /// The settings of `tab`, created from the last used ones on first use.
    fn responsive_entry(&mut self, tab: BrowserTabId) -> &mut ResponsiveState {
        let template = ResponsiveState {
            enabled: false,
            ..self.last_responsive
        };
        self.responsive.entry(tab).or_insert(template)
    }

    fn remember_responsive(&mut self, tab: BrowserTabId) {
        if let Some(state) = self.responsive.get(&tab) {
            self.last_responsive = ResponsiveState {
                enabled: false,
                ..*state
            };
        }
    }

    fn set_responsive_enabled(&mut self, enabled: bool, ctx: &mut ViewContext<Self>) {
        let Some(tab) = self.selected_tab(ctx).map(|tab| tab.id) else {
            return;
        };
        self.responsive_entry(tab).enabled = enabled;
        self.responsive_menu_open = false;
        self.responsive_quick_open = false;
        if !enabled {
            self.clear_emulation(tab, ctx);
        }
        self.sync_responsive_inputs(ctx);
        self.resize_visible_pages(ctx);
    }

    fn toggle_responsive(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(tab) = self.selected_tab(ctx).map(|tab| tab.id) else {
            return;
        };
        let enabled = !self.responsive_state(tab).enabled;
        self.set_responsive_enabled(enabled, ctx);
    }

    fn update_responsive(
        &mut self,
        change: impl FnOnce(&mut ResponsiveState),
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(tab) = self.selected_tab(ctx).map(|tab| tab.id) else {
            return;
        };
        change(self.responsive_entry(tab));
        self.remember_responsive(tab);
        self.sync_responsive_inputs(ctx);
    }

    /// Resizes the shown pages right away; waiting for the next paint would compose one frame at
    /// the old size, stretched.
    pub(super) fn resize_visible_pages(&mut self, ctx: &mut ViewContext<Self>) {
        let area = ctx.element_position_by_id(self.page_area_id.as_str());
        for tab in self.visible_tabs(ctx) {
            if let Some((_, page)) = self.coordinator.as_ref(ctx).native_page(tab, ctx)
                && page.is_visible()
                && let Some(bounds) = self.page_bounds(tab, area, ctx)
                && let Err(error) = page.set_bounds(bounds)
            {
                log::warn!("Browser page resize failed: {error:#}");
            }
        }
    }

    fn clear_emulation(&mut self, tab: BrowserTabId, ctx: &mut ViewContext<Self>) {
        if self.emulation.borrow_mut().remove(&tab).is_none() {
            return;
        }
        if let Some((_, page)) = self.coordinator.as_ref(ctx).native_page(tab, ctx) {
            let cleared = page
                .send_devtools_command(responsive::CLEAR_METRICS, "{}")
                .and_then(|()| {
                    page.send_devtools_command(responsive::SET_TOUCH, responsive::TOUCH_OFF_PARAMS)
                });
            if let Err(error) = cleared {
                log::warn!("Browser responsive mode could not be cleared: {error:#}");
            }
        }
    }

    pub(super) fn sync_responsive_inputs(&mut self, ctx: &mut ViewContext<Self>) {
        let state = self
            .selected_tab(ctx)
            .map(|tab| self.responsive_state(tab.id))
            .unwrap_or_default();
        for (editor, side) in [
            (self.responsive_width.clone(), state.width),
            (self.responsive_height.clone(), state.height),
        ] {
            editor.update(ctx, |editor, ctx| {
                editor.set_buffer_text_ignoring_undo(&side.to_string(), ctx)
            });
        }
        ctx.notify();
    }

    fn commit_responsive_inputs(&mut self, ctx: &mut ViewContext<Self>) {
        let width = responsive::parse_side(&self.responsive_width.as_ref(ctx).buffer_text(ctx));
        let height = responsive::parse_side(&self.responsive_height.as_ref(ctx).buffer_text(ctx));
        if let Some(tab) = self.selected_tab(ctx).map(|tab| tab.id) {
            let state = self.responsive_entry(tab);
            let size = (width.unwrap_or(state.width), height.unwrap_or(state.height));
            if size != (state.width, state.height) {
                state.set_size(size.0, size.1);
                self.remember_responsive(tab);
            }
        }
        self.sync_responsive_inputs(ctx);
    }

    /// Where `tab`'s page goes inside the page `area`: its half of a split view, then fitted to
    /// the responsive viewport.
    pub(super) fn page_bounds(
        &self,
        tab: BrowserTabId,
        area: Option<RectF>,
        app: &AppContext,
    ) -> Option<RectF> {
        let area = area?;
        let stage = match self.visible_pair(app) {
            Some((_, pair)) => match pair.side_of(tab) {
                Some(side) => split::page_rect(area, pair.ratio, side),
                None => area,
            },
            None => area,
        };
        let state = self.responsive_state(tab);
        Some(if state.enabled {
            state.fitted_rect(stage)
        } else {
            stage
        })
    }

    /// Places the page surface on the responsive stage when the mode is on for `tab`, and keeps the
    /// page's device metrics in step with the stage's fit.
    pub(super) fn responsive_stage(
        &self,
        tab: BrowserTabId,
        page: Rc<BrowserPage>,
        surface: Box<dyn Element>,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let state = self.responsive_state(tab);
        if !state.enabled {
            return surface;
        }
        let emulation = self.emulation.clone();
        let stage = FitStage::new(surface, state, move |scale| {
            let wanted = state.emulation(scale);
            let key = (Rc::as_ptr(&page) as usize, wanted);
            if emulation.borrow().get(&tab) == Some(&key) {
                return;
            }
            let applied = page
                .send_devtools_command(responsive::SET_METRICS, &wanted.metrics_params())
                .and_then(|()| {
                    page.send_devtools_command(responsive::SET_TOUCH, &wanted.touch_params())
                });
            match applied {
                Ok(()) => {
                    emulation.borrow_mut().insert(tab, key);
                }
                Err(error) => log::warn!("Browser responsive mode failed: {error:#}"),
            }
        });
        let theme = Appearance::as_ref(app).theme();
        Container::new(stage.finish())
            .with_background(theme.surface_2())
            .finish()
    }

    /// Device bar and breakpoint ruler, while responsive mode is on for the selected tab.
    pub(super) fn responsive_chrome(
        &self,
        appearance: &Appearance,
        theme: &WarpTheme,
        app: &AppContext,
    ) -> Option<Box<dyn Element>> {
        let (tab, state) = self.selected_responsive(app)?;
        let area = app.element_position_by_id_at_last_frame(self.window_id, &self.page_area_id);
        let stage = area.map(|area| match self.visible_pair(app) {
            Some((_, pair)) => pair
                .side_of(tab)
                .map_or(area, |side| split::page_rect(area, pair.ratio, side)),
            None => area,
        });
        let scale = stage.map(|stage| state.fit_scale(stage));
        Some(
            Flex::column()
                .with_child(view_responsive::device_bar(
                    appearance,
                    theme,
                    &state,
                    scale,
                    DeviceBarInputs {
                        width: &self.responsive_width,
                        height: &self.responsive_height,
                    },
                    self.responsive_menu_open,
                    app,
                ))
                .with_child(view_responsive::breakpoint_ruler(appearance, theme, &state))
                .finish(),
        )
    }
}

impl BrowserView {
    /// The selected tab's split pair, while its partner is still open.
    fn visible_pair(&self, app: &AppContext) -> Option<(BrowserTabId, SplitPair<BrowserTabId>)> {
        let selected = self.selected_tab(app)?.id;
        self.splits.pair_of(selected).map(|pair| (selected, *pair))
    }

    /// Tabs whose pages are on screen: the selected one and its split partner.
    pub(super) fn visible_tabs(&self, app: &AppContext) -> Vec<BrowserTabId> {
        match self.visible_pair(app) {
            Some((_, pair)) => vec![pair.left, pair.right],
            None => self
                .selected_tab(app)
                .map(|tab| tab.id)
                .into_iter()
                .collect(),
        }
    }

    /// Pairs, responsive settings and applied metrics of closed tabs are dropped.
    pub(super) fn forget_closed_tabs(&mut self, app: &AppContext) {
        let open: HashSet<BrowserTabId> = self
            .sessions(app)
            .into_iter()
            .flat_map(|session| session.tabs.into_iter().map(|tab| tab.id))
            .collect();
        self.splits.retain_existing(|tab| open.contains(&tab));
        self.panels.retain(|tab, _| open.contains(tab));
        self.tab_menu = self.tab_menu.filter(|tab| open.contains(tab));
        self.responsive.retain(|tab, _| open.contains(tab));
        self.requested.retain(|_, requested| match requested {
            RequestedTab::Open(tab) => open.contains(tab),
            RequestedTab::Opening | RequestedTab::Failed(_) => true,
        });
        self.emulation
            .borrow_mut()
            .retain(|tab, _| open.contains(tab));
        if self
            .drop_target
            .is_some_and(|(tab, _)| !open.contains(&tab))
        {
            self.drop_target = None;
        }
    }

    pub(super) fn split_menu(&self, selected: Option<&StoredTab>, app: &AppContext) -> SplitMenu {
        let Some(selected) = selected else {
            return SplitMenu::Unavailable;
        };
        if self.splits.pair_of(selected.id).is_some() {
            return SplitMenu::Paired(selected.id);
        }
        let candidates = self
            .current_session(app)
            .map(|session| {
                session
                    .tabs
                    .iter()
                    .filter(|tab| tab.id != selected.id)
                    .take(SPLIT_MENU_CANDIDATES)
                    .map(|tab| (tab.id, self.tab_title(tab)))
                    .collect()
            })
            .unwrap_or_default();
        SplitMenu::Candidates(candidates)
    }

    pub(super) fn handle_split_action(
        &mut self,
        action: &BrowserAction,
        ctx: &mut ViewContext<Self>,
    ) {
        let selected = self.selected_tab(ctx).map(|tab| tab.id);
        let area = ctx.element_position_by_id(self.page_area_id.as_str());
        let mut layout_changed = false;
        match action {
            BrowserAction::SplitWith(tab) => {
                if let Some(anchor) = selected {
                    layout_changed = self.splits.split(anchor, *tab, Side::Right);
                }
            }
            BrowserAction::Unsplit(tab) => layout_changed = self.splits.unsplit(*tab),
            BrowserAction::TabDragged { tab, x, y } => {
                let zone = area.and_then(|area| drop_zone(vec2f(*x as f32, *y as f32), area));
                let accepted = selected
                    .is_some_and(|anchor| *tab != anchor || self.splits.pair_of(anchor).is_some());
                let target = zone.filter(|_| accepted).map(|side| (*tab, side));
                if target != self.drop_target {
                    self.drop_target = target;
                    ctx.notify();
                }
            }
            BrowserAction::TabDropped(tab) => {
                match (self.drop_target.take(), selected) {
                    (Some((dropped, side)), Some(anchor)) if dropped == *tab => {
                        layout_changed = self.splits.split(anchor, dropped, side);
                    }
                    (Some(_), _) | (None, _) => {
                        // Dragging a paired tab anywhere but onto the page takes it out of the pair.
                        layout_changed = self.splits.unsplit(*tab);
                    }
                }
                ctx.notify();
            }
            BrowserAction::ResizeSplit { x } => {
                if let (Some(anchor), Some(area)) = (selected, area) {
                    self.splits.set_ratio(anchor, ratio_at(*x as f32, area));
                    layout_changed = true;
                }
            }
            BrowserAction::FocusSplitPage(tab) => {
                if selected != Some(*tab) {
                    self.handle_browser_action(&BrowserAction::SelectTab(*tab), ctx);
                }
            }
            BrowserAction::NewTab
            | BrowserAction::OpenTabMenu(_)
            | BrowserAction::ReloadTab(_)
            | BrowserAction::DuplicateTab(_)
            | BrowserAction::PinTab(..)
            | BrowserAction::MuteTab(..)
            | BrowserAction::CopyAddress(_)
            | BrowserAction::OpenTabExternal(_)
            | BrowserAction::CloseTabs(..)
            | BrowserAction::RestoreTab
            | BrowserAction::SelectTab(_)
            | BrowserAction::CloseTab(_)
            | BrowserAction::SelectGroup(_)
            | BrowserAction::Navigate(_)
            | BrowserAction::TakeControl(_)
            | BrowserAction::ReturnControl(_)
            | BrowserAction::OpenDevTools
            | BrowserAction::OpenExternal
            | BrowserAction::ToggleMenu
            | BrowserAction::CloseMenu
            | BrowserAction::SubmitAddress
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
            | BrowserAction::ResponsiveOff => {}
        }
        if layout_changed {
            self.resize_visible_pages(ctx);
            self.ensure_selected_page(false, ctx);
            self.sync_page_visibility(ctx);
            ctx.notify();
        }
    }

    /// The page area: one page, or two side by side, with the drop overlay while a tab is dragged
    /// over it.
    pub(super) fn page_area(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let selected = self.selected_tab(app);
        let content = match self.visible_pair(app) {
            Some((focused, pair)) => {
                let tabs = self
                    .current_session(app)
                    .map(|session| session.tabs)
                    .unwrap_or_default();
                let find = |id| tabs.iter().find(|tab| tab.id == id).cloned();
                let left =
                    self.tab_page(find(pair.left), &format!("{}-left", self.page_area_id), app);
                let right = self.tab_page(
                    find(pair.right),
                    &format!("{}-right", self.page_area_id),
                    app,
                );
                let side = pair.side_of(focused).unwrap_or(Side::Left);
                SavePosition::new(
                    view_split::split_layout(theme, left, right, pair.ratio, side, pair.left),
                    self.page_area_id.as_str(),
                )
                .finish()
            }
            None => self.tab_page(selected, self.page_area_id.as_str(), app),
        };
        match self.drop_target {
            Some((_, side)) => {
                let mut stack = Stack::new().with_child(content);
                stack.add_overlay_child(view_split::drop_overlay(appearance, theme, side));
                stack.finish()
            }
            None => content,
        }
    }
}
