use winit::window::CursorIcon;

use super::cursor_icon;

#[test]
fn system_cursor_ids_map_to_window_icons() {
    for (id, icon) in [
        (32512, CursorIcon::Default),
        (32513, CursorIcon::Text),
        (32514, CursorIcon::Wait),
        (32515, CursorIcon::Crosshair),
        (32642, CursorIcon::NwseResize),
        (32643, CursorIcon::NeswResize),
        (32644, CursorIcon::EwResize),
        (32645, CursorIcon::NsResize),
        (32646, CursorIcon::Move),
        (32648, CursorIcon::NotAllowed),
        (32649, CursorIcon::Pointer),
        (32650, CursorIcon::Progress),
        (32651, CursorIcon::Help),
    ] {
        assert_eq!(cursor_icon(id), icon, "system cursor {id}");
    }
}

#[test]
fn custom_and_unknown_cursors_fall_back_to_the_arrow() {
    // 0 is a page-defined CSS cursor; 32516 (IDC_UPARROW) and 32671 (IDC_PIN) have no equivalent.
    for id in [0, 1, 32516, 32671, u32::MAX] {
        assert_eq!(cursor_icon(id), CursorIcon::Default, "system cursor {id}");
    }
}
