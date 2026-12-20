//! Split view chrome of the browser pane: draggable tabs, the joined pair chip, the two halves
//! with their divider and the drop overlay shown while a tab is dragged over the page.

use std::cell::RefCell;
use std::collections::HashMap;

use pathfinder_color::ColorU;
use project_browser::BrowserTabId;
use warp_core::ui::Icon;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragAxis, Draggable,
    DraggableState, Element, Expanded, Flex, Hoverable, MainAxisAlignment, MainAxisSize,
    ParentElement, Rect, Shrinkable, Text,
};
use warpui::platform::Cursor;

use super::split::{DIVIDER_WIDTH, FOCUS_BAR_HEIGHT, Side};
use super::view::{BrowserAction, dispatch, fg_overlay, mouse_state, radius, sized_icon};
use crate::appearance::Appearance;

thread_local! {
    static DRAG_STATES: RefCell<HashMap<(&'static str, BrowserTabId), DraggableState>> =
        RefCell::new(HashMap::new());
}

fn drag_state(kind: &'static str, tab: BrowserTabId) -> DraggableState {
    DRAG_STATES.with(|states| states.borrow_mut().entry((kind, tab)).or_default().clone())
}

pub(super) fn is_tab_dragging(tab: BrowserTabId) -> bool {
    drag_state("tab", tab).is_dragging()
}

/// Lets a tab chip be dragged onto the page area to split the view, or out of its pair. The chip
/// stays in the strip while `ghost` follows the cursor.
pub(super) fn draggable_tab(
    tab: BrowserTabId,
    chip: Box<dyn Element>,
    ghost: Box<dyn Element>,
) -> Box<dyn Element> {
    Draggable::new(drag_state("tab", tab), chip)
        .with_keep_original_visible(true)
        .with_alternate_drag_element(ghost)
        .on_drag(move |ctx, _, rect, _| {
            let center = rect.center();
            dispatch(
                ctx,
                BrowserAction::TabDragged {
                    tab,
                    x: center.x().round() as i32,
                    y: center.y().round() as i32,
                },
            );
        })
        .on_drop(move |ctx, _, _, _| dispatch(ctx, BrowserAction::TabDropped(tab)))
        .finish()
}

/// Both tabs of a pair joined in one chip, with the button that undoes the split between them.
pub(super) fn pair_chip(
    theme: &WarpTheme,
    left: Box<dyn Element>,
    right: Box<dyn Element>,
    anchor: BrowserTabId,
) -> Box<dyn Element> {
    let hover = fg_overlay(theme, 10);
    let color = theme.accent();
    let unsplit = Hoverable::new(mouse_state("unsplit", pair_key(anchor)), move |mouse| {
        let mut body = Container::new(
            ConstrainedBox::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::Center)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(sized_icon(Icon::LayoutAlt01, color, 12.))
                    .finish(),
            )
            .with_width(20.)
            .with_height(20.)
            .finish(),
        )
        .with_corner_radius(radius(4.));
        if mouse.is_mouse_over_element() {
            body = body.with_background(hover);
        }
        body.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| dispatch(ctx, BrowserAction::Unsplit(anchor)))
    .finish();
    Container::new(
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(2.)
            .with_child(Shrinkable::new(1., left).finish())
            .with_child(unsplit)
            .with_child(Shrinkable::new(1., right).finish())
            .finish(),
    )
    .with_background(theme.accent().with_opacity(10))
    .with_border(Border::all(1.).with_border_fill(theme.accent().with_opacity(60)))
    .with_corner_radius(radius(6.))
    .with_padding_left(1.)
    .with_padding_right(1.)
    .finish()
}

fn pair_key(tab: BrowserTabId) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    tab.hash(&mut hasher);
    hasher.finish()
}

fn half(theme: &WarpTheme, page: Box<dyn Element>, focused: bool) -> Box<dyn Element> {
    let bar = if focused {
        theme.accent()
    } else {
        Fill::Solid(ColorU::transparent_black())
    };
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(
            ConstrainedBox::new(Rect::new().with_background(bar).finish())
                .with_height(FOCUS_BAR_HEIGHT)
                .finish(),
        )
        .with_child(Expanded::new(1., page).finish())
        .finish()
}

fn divider(theme: &WarpTheme, anchor: BrowserTabId) -> Box<dyn Element> {
    let line = theme.outline();
    let hover = theme.accent();
    let handle = Hoverable::new(
        mouse_state("split-divider", pair_key(anchor)),
        move |mouse| {
            let color = if mouse.is_mouse_over_element() {
                hover
            } else {
                line
            };
            ConstrainedBox::new(
                Container::new(
                    Align::new(
                        ConstrainedBox::new(Rect::new().with_background(color).finish())
                            .with_width(2.)
                            .finish(),
                    )
                    .finish(),
                )
                .finish(),
            )
            .with_width(DIVIDER_WIDTH)
            .finish()
        },
    )
    .with_cursor(Cursor::ResizeLeftRight)
    .finish();
    Draggable::new(drag_state("divider", anchor), handle)
        .with_drag_axis(DragAxis::HorizontalOnly)
        .on_drag(move |ctx, _, rect, _| {
            dispatch(
                ctx,
                BrowserAction::ResizeSplit {
                    x: rect.center().x().round() as i32,
                },
            );
        })
        .finish()
}

/// The two pages side by side; `left_share` is the left half's share of the width.
pub(super) fn split_layout(
    theme: &WarpTheme,
    left: Box<dyn Element>,
    right: Box<dyn Element>,
    left_share: f32,
    focused: Side,
    anchor: BrowserTabId,
) -> Box<dyn Element> {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(Expanded::new(left_share, half(theme, left, focused == Side::Left)).finish())
        .with_child(divider(theme, anchor))
        .with_child(
            Expanded::new(1. - left_share, half(theme, right, focused == Side::Right)).finish(),
        )
        .finish()
}

/// Covers the half of the page area a dragged tab would land in.
pub(super) fn drop_overlay(
    appearance: &Appearance,
    theme: &WarpTheme,
    side: Side,
) -> Box<dyn Element> {
    let accent = theme.accent();
    let background = theme.surface_2();
    let message = Container::new(
        Align::new(
            Container::new(
                Flex::column()
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(8.)
                    .with_child(sized_icon(Icon::LayoutAlt01, accent, 28.))
                    .with_child(
                        Text::new_inline(
                            "Solte a aba aqui para dividir a tela",
                            appearance.ui_font_family(),
                            13.,
                        )
                        .with_color(theme.main_text_color(background).into())
                        .soft_wrap(false)
                        .finish(),
                    )
                    .finish(),
            )
            .with_background(background)
            .with_corner_radius(radius(8.))
            .with_padding_left(16.)
            .with_padding_right(16.)
            .with_padding_top(12.)
            .with_padding_bottom(12.)
            .finish(),
        )
        .finish(),
    )
    .with_background(accent.with_opacity(20))
    .with_border(Border::all(2.).with_border_fill(accent))
    .with_corner_radius(radius(6.))
    .with_margin_left(6.)
    .with_margin_right(6.)
    .with_margin_top(6.)
    .with_margin_bottom(6.)
    .finish();
    let empty = || Expanded::new(1., Flex::row().finish()).finish();
    let zone = Expanded::new(1., message).finish();
    let (left, right) = match side {
        Side::Left => (zone, empty()),
        Side::Right => (empty(), zone),
    };
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(left)
        .with_child(right)
        .finish()
}
