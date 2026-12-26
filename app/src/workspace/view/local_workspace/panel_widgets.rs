//! Kit pieces shared by the project side panels (buttons, tags, pills, inputs).

use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{NewScrollable, ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ClippedScrollStateHandle, ConstrainedBox, Container, CrossAxisAlignment, Element,
    Expanded, Flex, Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement,
    ScrollbarWidth, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::{Coords, UiComponent as _, UiComponentStyles};
use warpui::ui_components::text_input::TextInput;
use warpui::{Action, ViewHandle};

use super::ws_style::{
    TooltipSide, fg_overlay, neutral, radius, sized_icon, tooltip, with_tooltip,
};
use crate::appearance::Appearance;
use crate::editor::EditorView;
use crate::ui_components::kikito_style::ghost_background;

pub(super) const GREEN_DOT: ColorU = ColorU {
    r: 0x1C,
    g: 0xA0,
    b: 0x5A,
    a: 0xFF,
};
pub(super) const GREEN_TEXT: ColorU = ColorU {
    r: 0x5F,
    g: 0xCB,
    b: 0x8E,
    a: 0xFF,
};
pub(super) const AMBER_DOT: ColorU = ColorU {
    r: 0xE5,
    g: 0xA0,
    b: 0x1A,
    a: 0xFF,
};
pub(super) const AMBER_TEXT: ColorU = ColorU {
    r: 0xF0,
    g: 0xC0,
    b: 0x62,
    a: 0xFF,
};
pub(super) const RED_TEXT: ColorU = ColorU {
    r: 0xF0,
    g: 0x70,
    b: 0x5F,
    a: 0xFF,
};
pub(super) const RED_BACKGROUND: ColorU = ColorU {
    r: 188,
    g: 54,
    b: 42,
    a: 31,
};
pub(super) const RED_BORDER: ColorU = ColorU {
    r: 188,
    g: 54,
    b: 42,
    a: 153,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ButtonVariant {
    Primary,
    Outline,
    Naked,
    Danger,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Tone {
    Neutral,
    Ok,
    Warn,
    Danger,
}

pub(super) fn label(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: Fill,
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
    color: Fill,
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
    color: Fill,
) -> Box<dyn Element> {
    Text::new_inline(text.into(), appearance.monospace_font_family(), size)
        .with_color(color.into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

/// Wrapping paragraph for explanations in empty and error states.
pub(super) fn paragraph(
    appearance: &Appearance,
    text: impl Into<String>,
    size: f32,
    color: Fill,
) -> Box<dyn Element> {
    Text::new(text.into(), appearance.ui_font_family(), size)
        .with_color(color.into())
        .finish()
}

pub(super) fn dot(color: ColorU, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(Flex::row().finish())
            .with_background(Fill::Solid(color))
            .with_corner_radius(radius(size / 2.))
            .finish(),
    )
    .with_width(size)
    .with_height(size)
    .finish()
}

/// 18px rounded tag, e.g. "Docker rodando" or "compose".
pub(super) fn tag(
    appearance: &Appearance,
    text: &str,
    tone: Tone,
    with_dot: bool,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let (color, border) = match tone {
        Tone::Neutral => (theme.sub_text_color(theme.surface_1()), theme.outline()),
        Tone::Ok => (
            Fill::Solid(GREEN_TEXT),
            Fill::Solid(ColorU::new(28, 160, 90, 128)),
        ),
        Tone::Warn => (
            Fill::Solid(AMBER_TEXT),
            Fill::Solid(ColorU::new(229, 160, 26, 128)),
        ),
        Tone::Danger => (Fill::Solid(RED_TEXT), Fill::Solid(RED_BORDER)),
    };
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.);
    if with_dot {
        row.add_child(dot(color.into(), 6.));
    }
    row.add_child(label(appearance, text, 10., color));
    ConstrainedBox::new(
        Container::new(row.finish())
            .with_padding_left(6.)
            .with_padding_right(6.)
            .with_border(Border::all(1.).with_border_fill(border))
            .with_corner_radius(radius(9.))
            .finish(),
    )
    .with_height(18.)
    .finish()
}

/// 16px pill on a neutral background, e.g. a published port.
pub(super) fn pill(appearance: &Appearance, text: &str, monospace: bool) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.main_text_color(theme.surface_1());
    let text = if monospace {
        mono(appearance, text, 10., color)
    } else {
        label(appearance, text, 10., color)
    };
    ConstrainedBox::new(
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(text)
                .finish(),
        )
        .with_padding_left(6.)
        .with_padding_right(6.)
        .with_background(neutral(theme, 15))
        .with_corner_radius(radius(8.))
        .finish(),
    )
    .with_height(16.)
    .finish()
}

/// Pill that toggles a log view option, highlighted while on.
pub(super) fn toggle_pill<A: Action + Clone>(
    appearance: &Appearance,
    text: &str,
    on: bool,
    state: MouseStateHandle,
    action: A,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = text.to_owned();
    Hoverable::new(state, move |mouse| {
        let background = if on {
            theme.accent().with_opacity(35)
        } else if mouse.is_mouse_over_element() {
            neutral(theme, 25)
        } else {
            neutral(theme, 15)
        };
        ConstrainedBox::new(
            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(label(
                        appearance,
                        text.clone(),
                        10.,
                        theme.main_text_color(theme.surface_1()),
                    ))
                    .finish(),
            )
            .with_padding_left(7.)
            .with_padding_right(7.)
            .with_background(background)
            .with_corner_radius(radius(9.))
            .finish(),
        )
        .with_height(18.)
        .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

/// 24px square button with a 14px icon; `active` keeps the hover background on.
pub(super) fn icon_button<A: Action + Clone>(
    appearance: &Appearance,
    icon: Icon,
    state: MouseStateHandle,
    action: A,
    tooltip_label: Option<&str>,
    active: bool,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let hovered = state.lock().unwrap().is_mouse_over_element();
    let button = Hoverable::new(state, move |mouse| {
        let glyph = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(sized_icon(icon, theme.foreground(), 14.))
            .finish();
        let mut button = Container::new(
            ConstrainedBox::new(glyph)
                .with_width(24.)
                .with_height(24.)
                .finish(),
        )
        .with_corner_radius(radius(4.));
        if let Some(background) =
            ghost_background(theme, mouse, active.then(|| fg_overlay(theme, 10)))
        {
            button = button.with_background(background);
        }
        button.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish();
    match tooltip_label {
        Some(text) if hovered => {
            with_tooltip(button, tooltip(appearance, text), TooltipSide::BelowRight)
        }
        _ => button,
    }
}

/// Small (24px) text button of the kit, optionally with a leading 12px icon.
pub(super) fn button<A: Action + Clone>(
    appearance: &Appearance,
    icon: Option<Icon>,
    text: &str,
    variant: ButtonVariant,
    state: MouseStateHandle,
    action: A,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = text.to_owned();
    Hoverable::new(state, move |mouse| {
        let foreground: Fill = match variant {
            ButtonVariant::Primary => Fill::Solid(ColorU::new(3, 19, 24, 255)),
            ButtonVariant::Danger => Fill::Solid(RED_TEXT),
            ButtonVariant::Outline | ButtonVariant::Naked => theme.foreground(),
        };
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.);
        if let Some(icon) = icon {
            row.add_child(sized_icon(icon, foreground, 12.));
        }
        row.add_child(
            Text::new_inline(text.clone(), appearance.ui_font_family(), 12.)
                .with_style(Properties::default().weight(Weight::Medium))
                .with_color(foreground.into())
                .soft_wrap(false)
                .finish(),
        );
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(row.finish())
                    .finish(),
            )
            .with_height(22.)
            .finish(),
        )
        .with_padding_left(8.)
        .with_padding_right(8.)
        .with_corner_radius(radius(4.));
        body = match variant {
            ButtonVariant::Primary => body
                .with_background(if mouse.is_mouse_over_element() {
                    theme.accent().with_opacity(80)
                } else {
                    theme.accent()
                })
                .with_border(Border::all(1.).with_border_fill(theme.accent())),
            ButtonVariant::Outline => {
                let body = body.with_border(Border::all(1.).with_border_fill(neutral(theme, 20)));
                match ghost_background(theme, mouse, None) {
                    Some(background) => body.with_background(background),
                    None => body,
                }
            }
            ButtonVariant::Naked | ButtonVariant::Danger => {
                let body = body.with_border(
                    Border::all(1.).with_border_fill(Fill::Solid(ColorU::transparent_black())),
                );
                match ghost_background(theme, mouse, None) {
                    Some(background) => body.with_background(background),
                    None => body,
                }
            }
        };
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

/// Segmented control item ("Este projeto", "Todos", detail tabs).
pub(super) fn segment<A: Action + Clone>(
    appearance: &Appearance,
    text: &str,
    on: bool,
    state: MouseStateHandle,
    action: A,
) -> Box<dyn Element> {
    segment_with_icon(appearance, None, text, on, state, action)
}

pub(super) fn segment_with_icon<A: Action + Clone>(
    appearance: &Appearance,
    icon: Option<Icon>,
    text: &str,
    on: bool,
    state: MouseStateHandle,
    action: A,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = text.to_owned();
    Hoverable::new(state, move |mouse| {
        let background = if on {
            Some(fg_overlay(theme, 15))
        } else if mouse.is_mouse_over_element() {
            Some(fg_overlay(theme, 8))
        } else {
            None
        };
        let color = if on {
            theme.main_text_color(theme.surface_1())
        } else {
            theme.sub_text_color(theme.surface_1())
        };
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(6.)
                    .with_children(icon.map(|icon| sized_icon(icon, color, 12.)))
                    .with_child(
                        Text::new_inline(text.clone(), appearance.ui_font_family(), 11.)
                            .with_style(Properties::default().weight(Weight::Medium))
                            .with_color(color.into())
                            .soft_wrap(false)
                            .finish(),
                    )
                    .finish(),
            )
            .with_height(22.)
            .finish(),
        )
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_corner_radius(radius(4.));
        if let Some(background) = background {
            body = body.with_background(background);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

/// Underlined tab of the container detail.
pub(super) fn detail_tab<A: Action + Clone>(
    appearance: &Appearance,
    text: &str,
    on: bool,
    state: MouseStateHandle,
    action: A,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text = text.to_owned();
    Hoverable::new(state, move |mouse| {
        let color = if on || mouse.is_mouse_over_element() {
            theme.main_text_color(theme.surface_1())
        } else {
            theme.sub_text_color(theme.surface_1())
        };
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(
                        Text::new_inline(text.clone(), appearance.ui_font_family(), 12.)
                            .with_style(Properties::default().weight(Weight::Medium))
                            .with_color(color.into())
                            .soft_wrap(false)
                            .finish(),
                    )
                    .finish(),
            )
            .with_height(32.)
            .finish(),
        )
        .with_padding_left(10.)
        .with_padding_right(10.);
        body = if on {
            body.with_border(Border::bottom(2.).with_border_fill(Fill::Solid(AMBER_DOT)))
        } else {
            body.with_border(
                Border::bottom(2.).with_border_fill(Fill::Solid(ColorU::transparent_black())),
            )
        };
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

/// Rounded, outlined box used for env, port and health rows.
pub(super) fn outlined_row(appearance: &Appearance, content: Box<dyn Element>) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_padding_top(7.)
        .with_padding_bottom(7.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(radius(6.))
        .finish()
}

pub(super) fn check_box(on: bool, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut mark = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center);
    if on {
        mark.add_child(sized_icon(
            Icon::Check,
            theme.main_text_color(theme.accent()),
            12.,
        ));
    }
    let mut container = Container::new(mark.finish())
        .with_uniform_padding(1.)
        .with_border(Border::all(1.).with_border_fill(if on {
            theme.accent()
        } else {
            fg_overlay(theme, 40)
        }))
        .with_corner_radius(radius(3.));
    if on {
        container = container.with_background(theme.accent());
    }
    ConstrainedBox::new(container.finish())
        .with_width(16.)
        .with_height(16.)
        .finish()
}

pub(super) fn overline(appearance: &Appearance, text: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    label(
        appearance,
        text.to_uppercase(),
        10.,
        theme.hint_text_color(theme.surface_1()),
    )
}

/// Search input.
pub(super) fn text_input(
    appearance: &Appearance,
    input: &ViewHandle<EditorView>,
    focused: bool,
) -> Box<dyn Element> {
    input_box(appearance, Some(Icon::Search), input, focused)
}

/// Form input.
pub(super) fn field(
    appearance: &Appearance,
    input: &ViewHandle<EditorView>,
    focused: bool,
) -> Box<dyn Element> {
    input_box(appearance, None, input, focused)
}

fn input_box(
    appearance: &Appearance,
    icon: Option<Icon>,
    input: &ViewHandle<EditorView>,
    focused: bool,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.);
    if let Some(icon) = icon {
        row.add_child(sized_icon(
            icon,
            theme.hint_text_color(theme.background()),
            12.,
        ));
    }
    let row = row
        .with_child(
            Expanded::new(
                1.,
                TextInput::new(
                    input.clone(),
                    UiComponentStyles::default()
                        .set_height(14.)
                        .set_padding(Coords::uniform(0.)),
                )
                .build()
                .finish(),
            )
            .finish(),
        )
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_background(theme.background())
            .with_border(Border::all(1.).with_border_fill(if focused {
                theme.accent()
            } else {
                fg_overlay(theme, 20)
            }))
            .with_padding_left(8.)
            .with_padding_right(8.)
            .with_corner_radius(radius(4.))
            .finish(),
    )
    .with_height(24.)
    .finish()
}

pub(super) fn scrollable(
    appearance: &Appearance,
    handle: ClippedScrollStateHandle,
    child: Box<dyn Element>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    NewScrollable::vertical(
        SingleAxisConfig::Clipped { handle, child },
        theme.sub_text_color(background).into(),
        theme.font_color(background).into(),
        warpui::elements::Fill::None,
    )
    .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
    .finish()
}
