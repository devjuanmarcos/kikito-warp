//! Theme-derived tokens and stateless building blocks for the redesigned settings screen.
// The redesign phases after F0 consume these items; until then most of them have no caller.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use pathfinder_color::ColorU;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Expanded,
    Flex, Hoverable, MainAxisAlignment, MainAxisSize, MouseStateHandle, ParentElement, Radius,
    Rect, Shrinkable, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::keymap::Keystroke;
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;
use warpui::ui_components::components::Coords;
use warpui::{Action, EventContext, SingletonEntity, ViewContext};

use crate::appearance::Appearance;
use crate::ui_components::icons::Icon;
pub(super) use crate::ui_components::kikito_style::{fg_overlay, ghost_background, neutral};
use crate::view_components::{Dropdown, DropdownItemAction};

pub(super) const ROW_MIN_HEIGHT: f32 = 52.;
pub(super) const COMPACT_ROW_MIN_HEIGHT: f32 = 40.;
pub(super) const KV_ROW_MIN_HEIGHT: f32 = 36.;
pub(super) const SELECT_HEIGHT: f32 = 28.;
pub(super) const SMALL_BUTTON_HEIGHT: f32 = 24.;
pub(super) const TAG_HEIGHT: f32 = 18.;
pub(super) const LEASE_HEIGHT: f32 = 22.;
pub(super) const FILTER_CHIP_HEIGHT: f32 = 22.;
pub(super) const SEGMENT_HEIGHT: f32 = 22.;
pub(super) const STATUS_DOT_SIZE: f32 = 8.;
const SEARCH_EDITOR_LINE_HEIGHT: f32 = 16.;

const BORDER_WIDTH: f32 = 1.;

pub(super) fn t_main(theme: &WarpTheme) -> Fill {
    theme.foreground().with_opacity(90)
}

pub(super) fn t_sub(theme: &WarpTheme) -> Fill {
    theme.foreground().with_opacity(60)
}

pub(super) fn t_hint(theme: &WarpTheme) -> Fill {
    theme.foreground().with_opacity(40)
}

pub(super) fn outline(theme: &WarpTheme) -> Fill {
    fg_overlay(theme, 10)
}

/// Text and icons drawn on an accent fill. The design's near-black teal is the dark theme
/// background, so the theme background keeps the same contrast on light themes.
pub(super) fn on_accent(theme: &WarpTheme) -> Fill {
    theme.background()
}

fn transparent() -> Fill {
    Fill::Solid(ColorU::transparent_black())
}

fn radius(pixels: f32) -> CornerRadius {
    CornerRadius::with_all(Radius::Pixels(pixels))
}

thread_local! {
    static MOUSE_STATES: RefCell<HashMap<(&'static str, i64), MouseStateHandle>> =
        RefCell::new(HashMap::new());
}

/// Returns the same `MouseStateHandle` for a given key across renders, for elements that have no
/// widget state to keep it in.
pub(super) fn mouse_state(kind: &'static str, id: i64) -> MouseStateHandle {
    MOUSE_STATES.with(|states| states.borrow_mut().entry((kind, id)).or_default().clone())
}

fn sized_icon(icon: Icon, color: Fill, size: f32) -> Box<dyn Element> {
    ConstrainedBox::new(icon.to_warpui_icon(color).finish())
        .with_width(size)
        .with_height(size)
        .finish()
}

fn ui_text(
    text: &str,
    size: f32,
    line_height: f32,
    color: Fill,
    weight: Weight,
    appearance: &Appearance,
) -> Text {
    Text::new(text.to_owned(), appearance.ui_font_family(), size)
        .with_color(color.into_solid())
        .with_line_height_ratio(line_height / size)
        .with_style(Properties::default().weight(weight))
}

fn label_text(text: &str, size: f32, color: Fill, weight: Weight, appearance: &Appearance) -> Text {
    Text::new_inline(text.to_owned(), appearance.ui_font_family(), size)
        .with_color(color.into_solid())
        .with_style(Properties::default().weight(weight))
        .with_clip(ClipConfig::ellipsis())
}

fn centered_row(children: Vec<Box<dyn Element>>, spacing: f32) -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(spacing)
        .with_children(children)
}

/// Fixed-height pill with a 1px border; `height` is the outer height including the border.
struct Pill {
    height: f32,
    padding_x: f32,
    corner_radius: f32,
    border: Fill,
    background: Option<Fill>,
}

impl Pill {
    fn wrap(self, content: Box<dyn Element>) -> Box<dyn Element> {
        let inner = ConstrainedBox::new(
            Container::new(content)
                .with_horizontal_padding(self.padding_x)
                .finish(),
        )
        .with_height(self.height - 2. * BORDER_WIDTH)
        .finish();
        let mut container = Container::new(inner)
            .with_border(Border::all(BORDER_WIDTH).with_border_fill(self.border))
            .with_corner_radius(radius(self.corner_radius));
        if let Some(background) = self.background {
            container = container.with_background(background);
        }
        container.finish()
    }
}

/// `.stitle`: page title, Semibold 20/26.
pub(super) fn section_title(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    ui_text(
        text,
        20.,
        26.,
        t_main(appearance.theme()),
        Weight::Semibold,
        appearance,
    )
    .finish()
}

/// `.sdesc`: page description under the title, 13/18.
pub(super) fn section_description(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    ui_text(
        text,
        13.,
        18.,
        t_sub(appearance.theme()),
        Weight::Normal,
        appearance,
    )
    .finish()
}

/// `.sgroup-title`: heading above a settings box, Semibold 12/16.
pub(super) fn group_title(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    ui_text(
        text,
        12.,
        16.,
        t_main(appearance.theme()),
        Weight::Semibold,
        appearance,
    )
    .finish()
}

/// `.sbox`: bordered, rounded group of rows separated by 1px outline dividers.
pub(super) fn settings_box(
    rows: Vec<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let divider = outline(theme);
    let column = Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_children(rows.into_iter().enumerate().map(|(index, row)| {
            if index == 0 {
                row
            } else {
                Container::new(row)
                    .with_border(Border::top(BORDER_WIDTH).with_border_fill(divider))
                    .finish()
            }
        }))
        .finish();
    Container::new(column)
        .with_border(Border::all(BORDER_WIDTH).with_border_fill(outline(theme)))
        .with_corner_radius(radius(8.))
        .with_background(fg_overlay(theme, 5))
        .finish()
}

struct RowFrame {
    min_height: f32,
    padding_top: f32,
    padding_bottom: f32,
    padding_left: f32,
    padding_right: f32,
}

impl RowFrame {
    fn wrap(
        self,
        leading: Box<dyn Element>,
        trailing: Option<Box<dyn Element>>,
    ) -> Box<dyn Element> {
        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(16.)
            .with_child(Expanded::new(1., leading).finish());
        if let Some(trailing) = trailing {
            row.add_child(trailing);
        }
        // The min height pads below a short row; Align keeps the row vertically centered in it.
        ConstrainedBox::new(
            Container::new(Align::new(row.finish()).finish())
                .with_padding_top(self.padding_top)
                .with_padding_bottom(self.padding_bottom)
                .with_padding_left(self.padding_left)
                .with_padding_right(self.padding_right)
                .finish(),
        )
        .with_min_height(self.min_height)
        .finish()
    }
}

/// `.srow`: label 13/18 with optional help 11/16 on the left and a control on the right.
pub(super) fn settings_row(
    label: &str,
    help: Option<&str>,
    trailing: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut text = Flex::column()
        .with_child(ui_text(label, 13., 18., t_main(theme), Weight::Normal, appearance).finish());
    if let Some(help) = help {
        text.add_child(
            Container::new(
                ui_text(help, 11., 16., t_sub(theme), Weight::Normal, appearance).finish(),
            )
            .with_padding_top(2.)
            .finish(),
        );
    }
    RowFrame {
        min_height: ROW_MIN_HEIGHT,
        padding_top: 10.,
        padding_bottom: 10.,
        padding_left: 14.,
        padding_right: 14.,
    }
    .wrap(text.finish(), trailing)
}

/// Compact row used by the keyboard shortcuts list: 12px label, min height 40.
pub(super) fn settings_row_compact(
    label: &str,
    trailing: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let label = label_text(
        label,
        12.,
        t_main(appearance.theme()),
        Weight::Normal,
        appearance,
    )
    .finish();
    RowFrame {
        min_height: COMPACT_ROW_MIN_HEIGHT,
        padding_top: 6.,
        padding_bottom: 6.,
        padding_left: 14.,
        padding_right: 14.,
    }
    .wrap(label, trailing)
}

/// Diagnostics row: 12px key on the left, monospace 11px value on the right.
pub(super) fn settings_kv_row(key: &str, value: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let key = label_text(key, 12., t_sub(theme), Weight::Normal, appearance).finish();
    let value = Shrinkable::new(
        1.,
        Text::new_inline(value.to_owned(), appearance.monospace_font_family(), 11.)
            .with_color(t_main(theme).into_solid())
            .with_clip(ClipConfig::ellipsis())
            .finish(),
    )
    .finish();
    RowFrame {
        min_height: KV_ROW_MIN_HEIGHT,
        padding_top: 6.,
        padding_bottom: 6.,
        padding_left: 14.,
        padding_right: 14.,
    }
    .wrap(key, Some(value))
}

/// Folder row: key and monospace path on the left, an action (usually a small button) on the
/// right, with the tighter right padding the button needs.
pub(super) fn settings_folder_row(
    key: &str,
    path: &str,
    action: Box<dyn Element>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let leading = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(16.)
        .with_child(label_text(key, 12., t_sub(theme), Weight::Normal, appearance).finish())
        .with_child(
            Shrinkable::new(
                1.,
                Text::new_inline(path.to_owned(), appearance.monospace_font_family(), 11.)
                    .with_color(t_main(theme).into_solid())
                    .with_clip(ClipConfig::ellipsis())
                    .finish(),
            )
            .finish(),
        )
        .finish();
    RowFrame {
        min_height: KV_ROW_MIN_HEIGHT,
        padding_top: 6.,
        padding_bottom: 6.,
        padding_left: 14.,
        padding_right: 8.,
    }
    .wrap(leading, Some(action))
}

/// Informational footer line: 12px icon and 11px hint text.
pub(super) fn page_hint(icon: Icon, text: &str, appearance: &Appearance) -> Box<dyn Element> {
    let color = t_hint(appearance.theme());
    Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.)
        .with_child(sized_icon(icon, color, 12.))
        .with_child(
            Shrinkable::new(
                1.,
                ui_text(text, 11., 16., color, Weight::Normal, appearance).finish(),
            )
            .finish(),
        )
        .finish()
}

/// `.seg`: stateless segmented control. `mouse_states` holds one handle per option, owned by the
/// caller so hover survives re-renders.
pub(super) fn segmented<T, A>(
    options: &[(T, &str)],
    selected: T,
    mouse_states: &[MouseStateHandle],
    on_select: impl Fn(T) -> A + 'static,
    appearance: &Appearance,
) -> Box<dyn Element>
where
    T: Copy + PartialEq + 'static,
    A: Action,
{
    debug_assert_eq!(options.len(), mouse_states.len());
    let theme = appearance.theme();
    let on_select = Rc::new(on_select);
    let segments = options
        .iter()
        .zip(mouse_states)
        .map(|(&(value, label), mouse_state)| {
            let is_selected = value == selected;
            let on_select = on_select.clone();
            Hoverable::new(mouse_state.clone(), |mouse| {
                let (color, background) = if is_selected {
                    (t_main(theme), Some(fg_overlay(theme, 15)))
                } else {
                    (t_sub(theme), ghost_background(theme, mouse, None))
                };
                let text = label_text(label, 11., color, Weight::Normal, appearance).finish();
                let mut segment = Container::new(
                    ConstrainedBox::new(
                        Container::new(centered_row(vec![text], 0.).finish())
                            .with_horizontal_padding(10.)
                            .finish(),
                    )
                    .with_height(SEGMENT_HEIGHT)
                    .finish(),
                )
                .with_corner_radius(radius(4.));
                if let Some(background) = background {
                    segment = segment.with_background(background);
                }
                segment.finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(on_select(value)))
            .finish()
        })
        .collect::<Vec<_>>();
    Container::new(centered_row(segments, 2.).finish())
        .with_uniform_padding(2.)
        .with_border(Border::all(BORDER_WIDTH).with_border_fill(outline(theme)))
        .with_corner_radius(radius(6.))
        .with_background(theme.background())
        .finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TagTone {
    Neutral,
    Ok,
    Warn,
}

impl TagTone {
    /// Text color for this tone.
    pub(super) fn text(self, theme: &WarpTheme) -> Fill {
        match self {
            TagTone::Neutral => t_sub(theme),
            TagTone::Ok => Fill::Solid(theme.ui_green_color()),
            TagTone::Warn => Fill::Solid(theme.ui_yellow_color()),
        }
    }

    /// Border color for this tone.
    pub(super) fn border(self, theme: &WarpTheme) -> Fill {
        match self {
            TagTone::Neutral => outline(theme),
            TagTone::Ok => Fill::Solid(theme.ui_green_color()).with_opacity(50),
            TagTone::Warn => Fill::Solid(theme.ui_yellow_color()).with_opacity(50),
        }
    }

    /// Background tint for a whole row in this tone (e.g. a conflicting shortcut).
    pub(super) fn row_background(self, theme: &WarpTheme) -> Option<Fill> {
        match self {
            TagTone::Neutral | TagTone::Ok => None,
            TagTone::Warn => Some(Fill::Solid(theme.ui_yellow_color()).with_opacity(8)),
        }
    }
}

/// `.tag`: 18px rounded status label.
pub(super) fn tag(text: &str, tone: TagTone, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let label = label_text(text, 10., tone.text(theme), Weight::Normal, appearance).finish();
    Pill {
        height: TAG_HEIGHT,
        padding_x: 6.,
        corner_radius: TAG_HEIGHT / 2.,
        border: tone.border(theme),
        background: None,
    }
    .wrap(centered_row(vec![label], 0.).finish())
}

/// `.lease`: accent-tinted chip that names an active agent lease.
pub(super) fn lease_chip(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let label = label_text(text, 11., t_main(theme), Weight::Normal, appearance).finish();
    Pill {
        height: LEASE_HEIGHT,
        padding_x: 8.,
        corner_radius: 4.,
        border: theme.accent(),
        background: Some(theme.accent().with_opacity(25)),
    }
    .wrap(centered_row(vec![label], 0.).finish())
}

/// `.code`: monospace block without soft wrap; overflowing lines end in an ellipsis.
pub(super) fn code_block(text: &str, font_size: f32, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let code = Text::new_inline(
        text.to_owned(),
        appearance.monospace_font_family(),
        font_size,
    )
    .with_color(t_sub(theme).into_solid())
    .with_line_height_ratio(18. / 12.)
    .with_clip(ClipConfig::ellipsis())
    .finish();
    Container::new(code)
        .with_padding_top(10.)
        .with_padding_bottom(10.)
        .with_horizontal_padding(12.)
        .with_background(theme.background())
        .with_border(Border::all(BORDER_WIDTH).with_border_fill(outline(theme)))
        .with_corner_radius(radius(6.))
        .finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KbdSize {
    /// 16px keycaps used inline in help text and cards.
    Small,
    /// 20px keycaps used in the keyboard shortcuts list.
    Row,
}

impl KbdSize {
    pub(super) fn height(self) -> f32 {
        match self {
            KbdSize::Small => 16.,
            KbdSize::Row => 20.,
        }
    }

    fn padding_x(self) -> f32 {
        match self {
            KbdSize::Small => 4.,
            KbdSize::Row => 6.,
        }
    }

    fn font_size(self) -> f32 {
        match self {
            KbdSize::Small => 10.,
            KbdSize::Row => 11.,
        }
    }
}

/// `.kbd`: one keycap per label, 4px apart.
pub(super) fn kbd_keys(
    keys: &[String],
    size: KbdSize,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let caps = keys
        .iter()
        .map(|key| {
            let label = label_text(
                key,
                size.font_size(),
                t_main(theme),
                Weight::Medium,
                appearance,
            )
            .finish();
            Container::new(
                ConstrainedBox::new(
                    Container::new(centered_row(vec![label], 0.).finish())
                        .with_horizontal_padding(size.padding_x())
                        .finish(),
                )
                .with_height(size.height())
                .finish(),
            )
            .with_background(neutral(theme, 15))
            .with_corner_radius(radius(3.))
            .finish()
        })
        .collect();
    centered_row(caps, 4.).finish()
}

/// Keycap labels for `keystroke` as printed on a Windows keyboard: modifiers first, in the order
/// Ctrl, Alt, Shift, Win, Meta, then the key.
pub(super) fn keystroke_labels(keystroke: &Keystroke) -> Vec<String> {
    let modifiers = [
        (keystroke.ctrl, "Ctrl"),
        (keystroke.alt, "Alt"),
        (keystroke.shift, "Shift"),
        (keystroke.cmd, "Win"),
        (keystroke.meta, "Meta"),
    ];
    modifiers
        .into_iter()
        .filter(|&(held, _)| held)
        .map(|(_, label)| label.to_owned())
        .chain(std::iter::once(key_label(&keystroke.key)))
        .collect()
}

fn key_label(key: &str) -> String {
    let named = match key {
        "up" => Some("↑"),
        "down" => Some("↓"),
        "left" => Some("←"),
        "right" => Some("→"),
        "enter" | "numpadenter" => Some("Enter"),
        "escape" => Some("Esc"),
        "backspace" => Some("Backspace"),
        "delete" => Some("Del"),
        "insert" => Some("Ins"),
        "tab" | "\t" => Some("Tab"),
        " " | "space" => Some("Espaço"),
        "pageup" => Some("PgUp"),
        "pagedown" => Some("PgDn"),
        "home" => Some("Home"),
        "end" => Some("End"),
        _ => None,
    };
    match named {
        Some(label) => label.to_owned(),
        None => key.to_uppercase(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ButtonKind {
    Outline,
    Primary,
    Naked,
    /// Square 24px button with only an icon.
    NakedIcon,
    Danger,
}

/// Background, border and content color of a small button in a given mouse state.
fn small_button_colors(
    kind: ButtonKind,
    theme: &WarpTheme,
    mouse: &warpui::elements::MouseState,
) -> (Option<Fill>, Fill, Fill) {
    match kind {
        ButtonKind::Outline => (
            ghost_background(theme, mouse, None),
            fg_overlay(theme, 20),
            t_main(theme),
        ),
        ButtonKind::Primary => {
            let background = if mouse.is_mouse_over_element() {
                theme.accent().with_opacity(85)
            } else {
                theme.accent()
            };
            (Some(background), transparent(), on_accent(theme))
        }
        ButtonKind::Naked => (
            ghost_background(theme, mouse, None),
            transparent(),
            t_sub(theme),
        ),
        ButtonKind::NakedIcon => (
            ghost_background(theme, mouse, None),
            transparent(),
            t_sub(theme),
        ),
        ButtonKind::Danger => {
            let error = Fill::Solid(theme.ui_error_color());
            (
                ghost_background(theme, mouse, None),
                error.with_opacity(50),
                error,
            )
        }
    }
}

/// `.btn.sm`: 24px button. Every kind keeps a 1px (possibly transparent) border so all kinds share
/// the same outer size.
pub(super) fn small_button(
    label: &str,
    icon: Option<Icon>,
    kind: ButtonKind,
    mouse_state: MouseStateHandle,
    on_click: impl Fn(&mut EventContext) + 'static,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    Hoverable::new(mouse_state, |mouse| {
        let (background, border, color) = small_button_colors(kind, theme, mouse);
        let mut content = Vec::new();
        if let Some(icon) = icon {
            content.push(sized_icon(icon, color, 14.));
        }
        if kind != ButtonKind::NakedIcon && !label.is_empty() {
            content.push(label_text(label, 12., color, Weight::Medium, appearance).finish());
        }
        let row = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_children(content)
            .finish();
        let inner_height = SMALL_BUTTON_HEIGHT - 2. * BORDER_WIDTH;
        let sized = match kind {
            ButtonKind::NakedIcon => ConstrainedBox::new(row)
                .with_width(inner_height)
                .with_height(inner_height)
                .finish(),
            ButtonKind::Outline | ButtonKind::Primary | ButtonKind::Naked | ButtonKind::Danger => {
                ConstrainedBox::new(Container::new(row).with_horizontal_padding(7.).finish())
                    .with_height(inner_height)
                    .finish()
            }
        };
        let mut button = Container::new(sized)
            .with_border(Border::all(BORDER_WIDTH).with_border_fill(border))
            .with_corner_radius(radius(4.));
        if let Some(background) = background {
            button = button.with_background(background);
        }
        button.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| on_click(ctx))
    .finish()
}

/// `.gchip`: filter chip with an optional count; `tone` colors the count.
pub(super) fn filter_chip(
    label: &str,
    count: Option<usize>,
    active: bool,
    tone: TagTone,
    mouse_state: MouseStateHandle,
    on_click: impl Fn(&mut EventContext) + 'static,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    Hoverable::new(mouse_state, |mouse| {
        let (label_color, border, background) = if active {
            (
                t_main(theme),
                fg_overlay(theme, 20),
                Some(fg_overlay(theme, 10)),
            )
        } else {
            (
                t_sub(theme),
                outline(theme),
                ghost_background(theme, mouse, None),
            )
        };
        let mut content =
            vec![label_text(label, 11., label_color, Weight::Normal, appearance).finish()];
        if let Some(count) = count {
            let count_color = match tone {
                TagTone::Neutral => t_hint(theme),
                TagTone::Ok | TagTone::Warn => tone.text(theme),
            };
            content.push(
                label_text(
                    &count.to_string(),
                    11.,
                    count_color,
                    Weight::Normal,
                    appearance,
                )
                .finish(),
            );
        }
        Pill {
            height: FILTER_CHIP_HEIGHT,
            padding_x: 7.,
            corner_radius: FILTER_CHIP_HEIGHT / 2.,
            border,
            background,
        }
        .wrap(centered_row(content, 6.).finish())
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| on_click(ctx))
    .finish()
}

/// Horizontal padding of a search field: the 28px nav search is tighter than the 30px page search.
pub(super) fn search_field_padding(height: f32) -> f32 {
    if height < 30. { 8. } else { 10. }
}

/// `.input`: frame around a single-line editor with a leading 14px search icon.
pub(super) fn search_field_frame(
    editor: Box<dyn Element>,
    height: f32,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(Icon::SearchSmall, t_hint(theme), 14.))
        .with_child(
            Expanded::new(
                1.,
                // A single-line editor fills the height it is given and draws its text at the
                // top, so it gets one line of height and is centered in the field.
                Align::new(
                    ConstrainedBox::new(editor)
                        .with_height(SEARCH_EDITOR_LINE_HEIGHT)
                        .finish(),
                )
                .left()
                .finish(),
            )
            .finish(),
        )
        .finish();
    Pill {
        height,
        padding_x: search_field_padding(height) - BORDER_WIDTH,
        corner_radius: 4.,
        border: fg_overlay(theme, 20),
        background: Some(theme.background()),
    }
    .wrap(row)
}

/// `.select`: restyles an existing dropdown's top bar to the 28px settings select. `width` is the
/// design's `min-width`; the top bar fills up to it.
pub(super) fn apply_kikito_select_style<A: DropdownItemAction>(
    dropdown: &mut Dropdown<A>,
    width: f32,
    ctx: &mut ViewContext<Dropdown<A>>,
) {
    let theme = Appearance::as_ref(ctx).theme();
    let background = theme.background();
    let font_color = t_main(theme).into_solid();
    dropdown.set_top_bar_height(SELECT_HEIGHT, ctx);
    dropdown.set_top_bar_max_width(width);
    dropdown.set_border_radius(radius(4.), ctx);
    dropdown.set_border_width(BORDER_WIDTH, ctx);
    dropdown.set_background(background.into(), ctx);
    dropdown.set_font_size(12., ctx);
    dropdown.set_font_color(font_color, ctx);
    dropdown.set_padding(
        Coords {
            top: 0.,
            bottom: 0.,
            left: 10.,
            right: 8.,
        },
        ctx,
    );
    dropdown.set_menu_width(width, ctx);
}

/// `.dot`: 8px status circle.
pub(super) fn status_dot(fill: Fill) -> Box<dyn Element> {
    ConstrainedBox::new(
        Rect::new()
            .with_background(fill)
            .with_corner_radius(CornerRadius::with_all(Radius::Percentage(50.)))
            .finish(),
    )
    .with_width(STATUS_DOT_SIZE)
    .with_height(STATUS_DOT_SIZE)
    .finish()
}

#[cfg(test)]
#[path = "kt_style_tests.rs"]
mod tests;
