use warpui::AppContext;
use warpui::windowing::winit::browser::set_browser_accelerators;

use crate::util::bindings::{CustomAction, custom_tag_to_keystroke, keybinding_name_to_keystroke};

/// Editable bindings that stay usable while a browser page has keyboard focus.
const BROWSER_SHORTCUT_BINDINGS: &[&str] = &["workspace:go_to_project"];

/// Lets the tab cycling and project switching shortcuts reach the workspace while a browser page
/// has keyboard focus, which would otherwise consume them.
pub(super) fn sync(ctx: &AppContext) {
    let keystrokes = [
        CustomAction::CycleNextSession,
        CustomAction::CyclePrevSession,
    ]
    .into_iter()
    .filter_map(|action| custom_tag_to_keystroke(action.into()))
    .chain(
        BROWSER_SHORTCUT_BINDINGS
            .iter()
            .filter_map(|name| keybinding_name_to_keystroke(name, ctx)),
    )
    .collect();
    set_browser_accelerators(keystrokes);
}
