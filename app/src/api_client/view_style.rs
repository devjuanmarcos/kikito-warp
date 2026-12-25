//! Building blocks for the API client pane, following the "Cliente de API" artboards of the
//! Kikito canvas (A1–A4) and the `kikito.css` tokens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::vec2f;
use warp_core::ui::Icon;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{
    Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Dismiss,
    DispatchEventResult, DropShadow, Element, EventHandler, Expanded, Flex, Hoverable,
    MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius, Rect,
    SizeConstraintCondition, SizeConstraintSwitch, Text, Wrap,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::{EntityId, EventContext};

use super::http::StatusClass;
use super::model::HttpMethod;
use super::view::ApiClientAction;
use crate::appearance::Appearance;
pub(super) use crate::ui_components::kikito_style::fg_overlay;

type MouseStateKey = (Option<EntityId>, &'static str, u64);

thread_local! {
    static MOUSE_STATES: RefCell<HashMap<MouseStateKey, MouseStateHandle>> =
        RefCell::new(HashMap::new());
    /// The view being rendered, so two API panes never share hover state.
    static RENDERING_VIEW: Cell<Option<EntityId>> = const { Cell::new(None) };
}

pub(super) fn set_rendering_view(view: EntityId) {
    RENDERING_VIEW.with(|cell| cell.set(Some(view)));
}

/// Same `MouseStateHandle` for a key across renders, so hover and press survive the rebuild.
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

/// Stable id for hover state keyed by text (request keys, folder paths).
pub(super) fn text_id(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub(super) fn dispatch(ctx: &mut EventContext, action: ApiClientAction) {
    ctx.dispatch_typed_action(action);
}

pub(super) fn radius(pixels: f32) -> CornerRadius {
    CornerRadius::with_all(Radius::Pixels(pixels))
}

pub(super) fn rgb(hex: u32) -> ColorU {
    ColorU::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

pub(super) fn rgba(hex: u32, alpha: u8) -> ColorU {
    ColorU::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

pub(super) fn method_color(method: HttpMethod) -> ColorU {
    match method {
        HttpMethod::Get => rgb(0x5FCB8E),
        HttpMethod::Post => rgb(0xF0C062),
        HttpMethod::Put | HttpMethod::Patch => rgb(0x19AAD8),
        HttpMethod::Delete => rgb(0xF0705F),
        HttpMethod::Ws => rgb(0xC9A2F2),
        HttpMethod::Head | HttpMethod::Options => rgb(0xA9A9B3),
    }
}

/// Text and background of the status pill.
pub(super) fn status_colors(status: u16) -> (ColorU, ColorU) {
    match StatusClass::of(status) {
        StatusClass::Success => (rgb(0x5FCB8E), rgba(0x1CA05A, 46)),
        StatusClass::Informational | StatusClass::Redirect => (rgb(0x7FD3EE), rgba(0x19AAD8, 46)),
        StatusClass::ClientError => (rgb(0xFF8A7A), rgba(0xBC362A, 60)),
        StatusClass::ServerError => (rgb(0xF0705F), rgba(0xBC362A, 77)),
    }
}

pub(super) const ERROR_TEXT: u32 = 0xFF8A7A;
pub(super) const PASS_TEXT: u32 = 0x5FCB8E;

/// Parses `#RRGGBB`, falling back to a neutral grey.
pub(super) fn parse_color(hex: Option<&str>) -> ColorU {
    hex.and_then(|hex| u32::from_str_radix(hex.trim_start_matches('#'), 16).ok())
        .map(rgb)
        .unwrap_or_else(|| rgb(0x8A8A94))
}

pub(super) fn label(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: impl Into<ColorU>,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.ui_font_family(), size)
        .with_color(color.into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

pub(super) fn strong(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: impl Into<ColorU>,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.ui_font_family(), size)
        .with_style(Properties::default().weight(Weight::Semibold))
        .with_color(color.into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

pub(super) fn mono(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: impl Into<ColorU>,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.monospace_font_family(), size)
        .with_color(color.into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

pub(super) fn mono_strong(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: impl Into<ColorU>,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.monospace_font_family(), size)
        .with_style(Properties::default().weight(Weight::Semibold))
        .with_color(color.into())
        .soft_wrap(false)
        .finish()
}

/// Wrapping paragraph text.
pub(super) fn paragraph(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: impl Into<ColorU>,
) -> Box<dyn Element> {
    Text::new(text.into(), appearance.ui_font_family(), size)
        .with_color(color.into())
        .finish()
}

/// Upper-case section caption (the design system's `overline`).
pub(super) fn overline(appearance: &Appearance, text: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    label(
        appearance,
        text.to_uppercase(),
        10.,
        theme.hint_text_color(theme.background()),
    )
}

pub(super) fn icon(icon: Icon, color: impl Into<Fill>, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color.into()).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

pub(super) fn dot(color: ColorU, size: f32) -> Box<dyn Element> {
    Container::new(
        ConstrainedBox::new(Rect::new().finish())
            .with_width(size)
            .with_height(size)
            .finish(),
    )
    .with_background(Fill::Solid(color))
    .with_corner_radius(radius(size / 2.))
    .finish()
}

pub(super) fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

pub(super) fn row() -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
}

/// Like [`row`], going on to another line when the width ends.
pub(super) fn wrapping_row() -> Wrap {
    Wrap::row().with_cross_axis_alignment(CrossAxisAlignment::Center)
}

pub(super) fn column() -> Flex {
    Flex::column().with_cross_axis_alignment(CrossAxisAlignment::Stretch)
}

pub(super) fn fixed_height(child: Box<dyn Element>, height: f32) -> Box<dyn Element> {
    ConstrainedBox::new(child).with_height(height).finish()
}

pub(super) fn max_width(child: Box<dyn Element>, width: f32) -> Box<dyn Element> {
    ConstrainedBox::new(child).with_max_width(width).finish()
}

/// `narrow` where there is less than `width` for it, and `wide` otherwise. The pane shares the
/// window with side panels and other panes, so the size of the window says nothing.
pub(super) fn by_width(
    width: f32,
    narrow: Box<dyn Element>,
    wide: Box<dyn Element>,
) -> Box<dyn Element> {
    let condition = SizeConstraintCondition::WidthLessThan(width);
    SizeConstraintSwitch::new(wide, [(condition, narrow)]).finish()
}

pub(super) fn fixed_width(child: Box<dyn Element>, width: f32) -> Box<dyn Element> {
    ConstrainedBox::new(child).with_width(width).finish()
}

pub(super) fn hline(theme: &WarpTheme) -> Box<dyn Element> {
    ConstrainedBox::new(Rect::new().with_background(theme.outline()).finish())
        .with_height(1.)
        .finish()
}

/// 24px naked icon button.
pub(super) fn icon_button(
    theme: &WarpTheme,
    key: (&'static str, u64),
    glyph: Icon,
    active: bool,
    action: ApiClientAction,
) -> Box<dyn Element> {
    let color = theme.foreground();
    Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let content = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(icon(glyph, color, 14.))
            .finish();
        let mut body = Container::new(
            ConstrainedBox::new(content)
                .with_width(24.)
                .with_height(24.)
                .finish(),
        )
        .with_corner_radius(radius(4.));
        if mouse.is_mouse_over_element() && mouse.is_clicked() {
            body = body.with_background(fg_overlay(theme, 15));
        } else if mouse.is_mouse_over_element() || active {
            body = body.with_background(fg_overlay(theme, 10));
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
    .finish()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Primary,
    Outline,
    /// Outline with the pressed (`on`) background.
    OutlineOn,
}

/// Text button with an optional leading icon. Without `text`, only the icon.
#[allow(clippy::too_many_arguments)]
pub(super) fn button(
    appearance: &Appearance,
    key: (&'static str, u64),
    text: &str,
    glyph: Option<Icon>,
    kind: ButtonKind,
    height: f32,
    enabled: bool,
    action: ApiClientAction,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let family = appearance.ui_font_family();
    let text = text.to_owned();
    let (background, text_color) = match kind {
        ButtonKind::Primary => (Some(theme.accent()), theme.main_text_color(theme.accent())),
        ButtonKind::Outline => (None, theme.main_text_color(theme.background())),
        ButtonKind::OutlineOn => (
            Some(fg_overlay(theme, 10)),
            theme.main_text_color(theme.background()),
        ),
    };
    let text_color = if enabled {
        text_color
    } else {
        fg_overlay(theme, 40)
    };
    let mut hoverable = Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let mut content = Flex::row()
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.);
        if let Some(glyph) = glyph {
            content.add_child(icon(glyph, text_color, 13.));
        }
        if !text.is_empty() {
            content.add_child(
                Text::new_inline(text.clone(), family, 12.)
                    .with_style(Properties::default().weight(Weight::Semibold))
                    .with_color(text_color.into())
                    .soft_wrap(false)
                    .finish(),
            );
        }
        let mut body = Container::new(
            ConstrainedBox::new(content.finish())
                .with_height(height - 2.)
                .finish(),
        )
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_corner_radius(radius(4.));
        let hovered = enabled && mouse.is_mouse_over_element();
        body = match kind {
            ButtonKind::Primary => {
                body.with_border(Border::all(1.).with_border_fill(theme.accent()))
            }
            ButtonKind::Outline | ButtonKind::OutlineOn => {
                body.with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 20)))
            }
        };
        match (background, hovered) {
            (Some(background), false) => body = body.with_background(background),
            (Some(_), true) if kind == ButtonKind::Primary => {
                body = body.with_background(theme.accent_button_color())
            }
            (_, true) => body = body.with_background(fg_overlay(theme, 10)),
            (None, false) => {}
        }
        body.finish()
    });
    if enabled {
        hoverable = hoverable
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| dispatch(ctx, action.clone()));
    }
    hoverable.finish()
}

/// Editor tab with the accent underline when selected.
pub(super) fn tab(
    appearance: &Appearance,
    key: (&'static str, u64),
    text: &str,
    selected: bool,
    badge: Option<String>,
    action: ApiClientAction,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let family = appearance.ui_font_family();
    let text = text.to_owned();
    Hoverable::new(mouse_state(key.0, key.1), move |mouse| {
        let color = if selected || mouse.is_mouse_over_element() {
            theme.main_text_color(theme.background())
        } else {
            theme.sub_text_color(theme.background())
        };
        let mut content = Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(5.)
            .with_child(
                Text::new_inline(text.clone(), family, 12.)
                    .with_style(Properties::default().weight(Weight::Medium))
                    .with_color(color.into())
                    .soft_wrap(false)
                    .finish(),
            );
        if let Some(badge) = &badge {
            content.add_child(
                Container::new(
                    Text::new_inline(badge.clone(), family, 9.)
                        .with_color(color.into())
                        .soft_wrap(false)
                        .finish(),
                )
                .with_padding_left(5.)
                .with_padding_right(5.)
                .with_background(fg_overlay(theme, 10))
                .with_corner_radius(radius(7.))
                .finish(),
            );
        }
        let underline = if selected {
            theme.accent()
        } else {
            Fill::Solid(ColorU::transparent_black())
        };
        Container::new(
            ConstrainedBox::new(content.finish())
                .with_height(30.)
                .finish(),
        )
        .with_padding_left(2.)
        .with_padding_right(2.)
        .with_margin_right(14.)
        .with_border(Border::bottom(2.).with_border_fill(underline))
        .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, action.clone()))
    .finish()
}

/// Bordered field around an editor (`input sm`).
pub(super) fn field(theme: &WarpTheme, child: Box<dyn Element>, height: f32) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(child)
            .with_padding_left(8.)
            .with_padding_right(8.)
            .with_padding_top(((height - 18.) / 2.).max(2.))
            .with_background(theme.surface_1())
            .with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 20)))
            .with_corner_radius(radius(4.))
            .finish(),
    )
    .with_height(height)
    .finish()
}

pub(super) enum MenuEntry {
    Header(String),
    Item(MenuItem),
    Note(String),
    Separator,
}

pub(super) struct MenuItem {
    pub(super) label: String,
    pub(super) detail: Option<String>,
    pub(super) checked: bool,
    pub(super) color: Option<ColorU>,
    pub(super) glyph: Option<Icon>,
    pub(super) danger: bool,
    /// `None` renders the item disabled.
    pub(super) action: Option<ApiClientAction>,
}

impl MenuItem {
    pub(super) fn new(label: impl Into<String>, action: Option<ApiClientAction>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            checked: false,
            color: None,
            glyph: None,
            danger: false,
            action,
        }
    }

    pub(super) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(super) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub(super) fn color(mut self, color: ColorU) -> Self {
        self.color = Some(color);
        self
    }

    pub(super) fn glyph(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub(super) fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

/// Dropdown panel (`.menu`). Every item closes the menu through `close` before dispatching.
pub(super) fn menu(
    appearance: &Appearance,
    key: &'static str,
    width: f32,
    entries: Vec<MenuEntry>,
    close: ApiClientAction,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_2();
    let mut column = column();
    for (index, entry) in entries.into_iter().enumerate() {
        column.add_child(match entry {
            MenuEntry::Header(text) => Container::new(label(
                appearance,
                text.to_uppercase(),
                10.,
                theme.hint_text_color(background),
            ))
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_padding_top(4.)
            .with_padding_bottom(4.)
            .finish(),
            MenuEntry::Note(text) => Container::new(paragraph(
                appearance,
                text,
                11.,
                theme.sub_text_color(background),
            ))
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_padding_top(4.)
            .with_padding_bottom(4.)
            .finish(),
            MenuEntry::Separator => Container::new(hline(theme))
                .with_margin_top(4.)
                .with_margin_bottom(4.)
                .finish(),
            MenuEntry::Item(item) => menu_row(appearance, key, index as u64, item, close.clone()),
        });
    }
    let panel = ConstrainedBox::new(
        Container::new(column.finish())
            .with_background(background)
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(5.))
            .with_padding_top(6.)
            .with_padding_bottom(6.)
            .with_drop_shadow(
                DropShadow::new_with_standard_offset_and_spread(ColorU::new(0, 0, 0, 102))
                    .with_offset(vec2f(0., 8.)),
            )
            .finish(),
    )
    .with_width(width)
    .finish();
    let escape = close.clone();
    let panel = EventHandler::new(panel)
        .on_left_mouse_down(|_, _, _| DispatchEventResult::StopPropagation)
        .on_keydown(move |ctx, _, keystroke| {
            if keystroke.key.eq_ignore_ascii_case("escape") {
                dispatch(ctx, escape.clone());
                DispatchEventResult::StopPropagation
            } else {
                DispatchEventResult::PropagateToParent
            }
        })
        .with_always_handle()
        .finish();
    Dismiss::new(panel)
        .on_dismiss(move |ctx, _| dispatch(ctx, close.clone()))
        .prevent_interaction_with_other_elements()
        .dismiss_on_right_click()
        .finish()
}

fn menu_row(
    appearance: &Appearance,
    key: &'static str,
    index: u64,
    item: MenuItem,
    close: ApiClientAction,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_2();
    let MenuItem {
        label: text,
        detail,
        checked,
        color,
        glyph,
        danger,
        action,
    } = item;
    let enabled = action.is_some();
    let mut hoverable = Hoverable::new(mouse_state(key, index), move |mouse| {
        let highlighted = enabled && mouse.is_mouse_over_element();
        let text_color = if !enabled {
            fg_overlay(theme, 40)
        } else if danger {
            Fill::Solid(theme.ui_error_color())
        } else {
            theme.main_text_color(background)
        };
        let mut content = row().with_spacing(8.);
        if let Some(color) = color {
            content.add_child(dot(color, 8.));
        }
        if let Some(glyph) = glyph {
            content.add_child(icon(glyph, text_color, 13.));
        }
        content.add_child(
            Expanded::new(1., label(appearance, text.clone(), 12., text_color)).finish(),
        );
        if let Some(detail) = &detail {
            content.add_child(mono(
                appearance,
                detail.clone(),
                10.,
                theme.hint_text_color(background),
            ));
        }
        if checked {
            content.add_child(icon(Icon::Check, theme.accent(), 12.));
        }
        let mut body = Container::new(content.finish())
            .with_padding_left(12.)
            .with_padding_right(12.)
            .with_padding_top(5.)
            .with_padding_bottom(5.);
        if highlighted {
            body = body.with_background(fg_overlay(theme, 10));
        }
        body.finish()
    });
    if let Some(action) = action {
        hoverable = hoverable
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                dispatch(ctx, close.clone());
                dispatch(ctx, action.clone());
            });
    }
    hoverable.finish()
}

#[cfg(test)]
#[path = "view_style_tests.rs"]
mod tests;
