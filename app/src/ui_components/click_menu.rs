//! Right-click menus of list rows, opened at the click.

use pathfinder_geometry::vector::Vector2F;
use warpui::EventContext;
use warpui::elements::{
    ChildAnchor, DispatchEventResult, Element, EventHandler, OffsetPositioning, ParentAnchor,
    ParentElement, ParentOffsetBounds, SavePosition, Stack,
};

/// Calls `open` on a right click with the click's offset from the row's top-left corner, and shows
/// `menu` at its offset: pushed inside the window, and never clipped by the row's panel.
pub(crate) fn with_click_menu(
    row: Box<dyn Element>,
    position_id: String,
    open: impl Fn(&mut EventContext, Vector2F) + 'static,
    menu: Option<(Vector2F, Box<dyn Element>)>,
) -> Box<dyn Element> {
    let row = SavePosition::new(row, &position_id).finish();
    let row = EventHandler::new(row)
        .on_right_mouse_down(move |ctx, _, position, _| {
            let Some(bounds) = ctx.element_position_by_id(&position_id) else {
                return DispatchEventResult::PropagateToParent;
            };
            open(ctx, position - bounds.origin());
            DispatchEventResult::StopPropagation
        })
        .finish();
    let Some((offset, menu)) = menu else {
        return row;
    };
    let mut anchor = Stack::new().with_child(row);
    anchor.add_positioned_overlay_child(
        menu,
        OffsetPositioning::offset_from_parent(
            offset,
            ParentOffsetBounds::WindowByPosition,
            ParentAnchor::TopLeft,
            ChildAnchor::TopLeft,
        ),
    );
    anchor.finish()
}
