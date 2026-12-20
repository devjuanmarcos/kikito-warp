use pathfinder_geometry::vector::vec2f;
use warp_core::ui::theme::Fill;
use warpui::elements::{
    Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Expanded, Flex,
    Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::button::{ButtonVariant, TextAndIcon, TextAndIconAlignment};
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};

use super::SettingsSection;
use super::settings_page::{MatchData, NAV_ITEM_LEFT_MARGIN};
use crate::appearance::Appearance;
use crate::ui_components::icons::Icon;

/// The font size for subpage items inside an umbrella.
const SUBPAGE_FONT_SIZE: f32 = 10.;

/// Left margin for subpage items inside an umbrella (top-level margin + indent).
const SUBPAGE_LEFT_MARGIN: f32 = NAV_ITEM_LEFT_MARGIN + 12.;

/// A collapsible group of settings subpages in the sidebar.
pub struct SettingsUmbrella {
    pub label: &'static str,
    pub subpages: Vec<SettingsSection>,
    pub expanded: bool,
    /// Saved expanded state from before search began, restored when search is cleared.
    pub pre_search_expanded: Option<bool>,
    pub button_state_handle: MouseStateHandle,
    pub subpage_button_states: Vec<MouseStateHandle>,
}

impl SettingsUmbrella {
    pub fn new(label: &'static str, subpages: Vec<SettingsSection>) -> Self {
        let subpage_count = subpages.len();
        Self {
            label,
            subpages,
            expanded: false,
            pre_search_expanded: None,
            button_state_handle: MouseStateHandle::default(),
            subpage_button_states: (0..subpage_count)
                .map(|_| MouseStateHandle::default())
                .collect(),
        }
    }

    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// Returns true if `section` is one of this umbrella's subpages.
    pub fn contains(&self, section: SettingsSection) -> bool {
        self.subpages.contains(&section)
    }

    /// Render the umbrella header row (label + chevron).
    /// Returns a `Hoverable` so the entire row shares a single hover/click
    /// target — i.e. the hover styling and pointing-hand cursor apply to the
    /// whole clickable area rather than just the text.
    pub fn render_umbrella_row(&self, appearance: &Appearance) -> Hoverable {
        let chevron_icon = if self.expanded {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };

        // Initial chevron color is overridden by the button's font_color when
        // rendered, so this just seeds a sensible default.
        let text_color = appearance.theme().nonactive_ui_text_color();

        // Use a single full-width text button with a text+icon label so the
        // text label aligns with other top-level settings items and the
        // chevron sits flush-right — while the whole button area receives the
        // hover styling and pointing-hand cursor.
        appearance
            .ui_builder()
            .button(ButtonVariant::Text, self.button_state_handle.clone())
            .with_text_and_icon_label(TextAndIcon::new(
                TextAndIconAlignment::TextFirst,
                self.label.to_string(),
                chevron_icon.to_warpui_icon(text_color),
                MainAxisSize::Max,
                MainAxisAlignment::SpaceBetween,
                vec2f(16., 16.),
            ))
            .with_style(
                UiComponentStyles::default()
                    .set_border_width(0.)
                    .set_margin(Coords::default().left(NAV_ITEM_LEFT_MARGIN))
                    .set_padding(Coords::uniform(8.)),
            )
            .build()
    }

    /// Render a single subpage button within this umbrella.
    pub fn render_subpage_button(
        &self,
        index: usize,
        appearance: &Appearance,
        match_data: MatchData,
        is_active: bool,
    ) -> Option<Hoverable> {
        let section = self.subpages.get(index)?;
        let mouse_state = self.subpage_button_states.get(index)?.clone();

        let label = section.to_string() + &match_data.to_string();

        let hoverable = appearance
            .ui_builder()
            .button(
                if is_active {
                    ButtonVariant::Accent
                } else {
                    ButtonVariant::Text
                },
                mouse_state,
            )
            .with_text_label(label)
            .with_style(
                UiComponentStyles::default()
                    .set_border_width(0.)
                    .set_margin(Coords::default().left(SUBPAGE_LEFT_MARGIN))
                    .set_padding(Coords::uniform(8.))
                    .set_font_size(SUBPAGE_FONT_SIZE),
            )
            .build();

        Some(hoverable)
    }
}

/// A sidebar navigation item: a direct page link, a collapsible umbrella or a group label.
pub enum SettingsNavItem {
    /// A top-level page that is rendered directly in the sidebar.
    Page(SettingsSection),
    /// A collapsible group header whose children are subpage sections.
    Umbrella(SettingsUmbrella),
    /// A non-interactive label above the pages that follow it.
    Group(&'static str),
}

const NAV_ITEM_HEIGHT: f32 = 30.;
const NAV_ICON_SIZE: f32 = 14.;
const NAV_FONT_SIZE: f32 = 12.;

/// Group label above a run of pages (`.snav-group`: 10px uppercase hint, padding 12 16 4).
pub fn render_nav_group(label: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Container::new(
        Text::new_inline(label.to_uppercase(), appearance.ui_font_family(), 10.)
            .with_color(theme.foreground().with_opacity(40).into())
            .soft_wrap(false)
            .finish(),
    )
    .with_padding_top(12.)
    .with_padding_bottom(4.)
    .with_padding_left(16.)
    .with_padding_right(16.)
    .finish()
}

/// Sidebar page row (`.navitem`): 30px, icon 14, label 12; the active row is filled, outlined and
/// semibold. `badge` sits flush right (a search match count or a short tag).
pub fn render_nav_item(
    section: SettingsSection,
    badge: Option<String>,
    active: bool,
    mouse: MouseStateHandle,
    appearance: &Appearance,
) -> Hoverable {
    let theme = appearance.theme();
    let family = appearance.ui_font_family();
    let main = theme.foreground().with_opacity(90);
    let sub = theme.foreground().with_opacity(60);
    let hint = theme.foreground().with_opacity(40);
    let active_fill = theme.foreground().with_opacity(10);
    let active_border = theme.foreground().with_opacity(15);
    let hover_fill = theme.foreground().with_opacity(5);
    let icon = section.icon();
    let label = section.to_string();
    Hoverable::new(mouse, move |mouse| {
        let color = if active { main } else { sub };
        let mut text = Text::new_inline(label.clone(), family, NAV_FONT_SIZE)
            .with_color(color.into())
            .soft_wrap(false)
            .with_clip(ClipConfig::ellipsis());
        if active {
            text = text.with_style(Properties::default().weight(Weight::Semibold));
        }
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.)
            .with_child(
                ConstrainedBox::new(icon.to_warpui_icon(color).finish())
                    .with_width(NAV_ICON_SIZE)
                    .with_height(NAV_ICON_SIZE)
                    .finish(),
            )
            .with_child(Expanded::new(1., text.finish()).finish());
        if let Some(badge) = &badge {
            row.add_child(
                Text::new_inline(badge.clone(), family, 10.)
                    .with_color(hint.into())
                    .soft_wrap(false)
                    .finish(),
            );
        }
        let (background, border) = if active {
            (Some(active_fill), active_border)
        } else if mouse.is_mouse_over_element() {
            (
                Some(hover_fill),
                Fill::Solid(pathfinder_color::ColorU::transparent_black()),
            )
        } else {
            (
                None,
                Fill::Solid(pathfinder_color::ColorU::transparent_black()),
            )
        };
        let mut body = Container::new(
            ConstrainedBox::new(row.finish())
                .with_height(NAV_ITEM_HEIGHT - 2.)
                .finish(),
        )
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_margin_left(8.)
        .with_margin_right(8.)
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(4.)))
        .with_border(Border::all(1.).with_border_fill(border));
        if let Some(background) = background {
            body = body.with_background(background);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
}
