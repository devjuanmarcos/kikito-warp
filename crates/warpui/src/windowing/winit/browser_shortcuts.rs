//! Which keystrokes a focused page leaves to the app.

use std::cell::RefCell;

use crate::keymap::Keystroke;

thread_local! {
    static ACCELERATORS: RefCell<Option<Vec<Keystroke>>> = const { RefCell::new(None) };
}

/// Keystrokes intercepted when the app never set its own.
const DEFAULT_ACCELERATORS: &[&str] = &["ctrl-tab", "ctrl-shift-tab"];

/// Sets the keystrokes taken from a focused page and dispatched to its window's keymap instead.
/// Keystrokes without Ctrl, Alt or Cmd, and the page's editing shortcuts, are never taken.
pub fn set_browser_accelerators(keystrokes: Vec<Keystroke>) {
    ACCELERATORS.with_borrow_mut(|accelerators| *accelerators = Some(keystrokes));
}

/// Clipboard, undo, select-all, find and address-bar shortcuts that belong to the page.
fn is_page_editing_shortcut(keystroke: &Keystroke) -> bool {
    keystroke.ctrl
        && !keystroke.alt
        && matches!(
            keystroke.key.to_ascii_lowercase().as_str(),
            "a" | "c" | "f" | "l" | "v" | "x" | "y" | "z"
        )
}

pub(super) fn should_intercept(keystroke: &Keystroke, accelerators: &[Keystroke]) -> bool {
    (keystroke.ctrl || keystroke.alt || keystroke.cmd)
        && !is_page_editing_shortcut(keystroke)
        && accelerators.contains(keystroke)
}

pub(super) fn is_intercepted(keystroke: &Keystroke) -> bool {
    ACCELERATORS.with_borrow(|accelerators| match accelerators {
        Some(accelerators) => should_intercept(keystroke, accelerators),
        None => {
            let defaults: Vec<Keystroke> = DEFAULT_ACCELERATORS
                .iter()
                .filter_map(|source| Keystroke::parse(source).ok())
                .collect();
            should_intercept(keystroke, &defaults)
        }
    })
}
