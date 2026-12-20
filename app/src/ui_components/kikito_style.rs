//! Theme-derived tokens and interaction helpers shared by the Kikito-styled surfaces.

use warp_core::ui::color::blend::Blend;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::MouseState;

/// Translucent foreground over whatever is behind (the design system's `fg-overlay-N`).
pub(crate) fn fg_overlay(theme: &WarpTheme, percent: u8) -> Fill {
    theme.foreground().with_opacity(percent)
}

/// Opaque tone between the theme background and foreground (the design system's `neutral-N`).
pub(crate) fn neutral(theme: &WarpTheme, percent: u8) -> Fill {
    Fill::Solid(theme.background().into_solid()).blend(&theme.foreground().with_opacity(percent))
}

pub(crate) fn pressed(mouse: &MouseState) -> bool {
    mouse.is_mouse_over_element() && mouse.is_clicked()
}

/// Background of a naked/ghost button: transparent, `fg-overlay-2` on hover, `fg-overlay-3` on press.
pub(crate) fn ghost_background(
    theme: &WarpTheme,
    mouse: &MouseState,
    active: Option<Fill>,
) -> Option<Fill> {
    if pressed(mouse) {
        Some(fg_overlay(theme, 15))
    } else if mouse.is_mouse_over_element() {
        Some(fg_overlay(theme, 10))
    } else {
        active
    }
}
