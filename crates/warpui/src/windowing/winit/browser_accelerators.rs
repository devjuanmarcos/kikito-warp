//! App shortcuts pressed while a page has keyboard focus. WebView2 handles keys such as Ctrl+Tab
//! itself, so without this they would never reach the window's keymap.

use std::cell::RefCell;

use anyhow::Result;
use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, ICoreWebView2Controller,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};
use winit::event_loop::EventLoopProxy;

use super::Window;
use crate::AppContext;
use crate::event::{Event, KeyEventDetails};
use crate::keymap::Keystroke;
use crate::windowing::winit::CustomEvent;

thread_local! {
    static ACCELERATORS: RefCell<Option<Vec<Keystroke>>> = const { RefCell::new(None) };
    static EVENT_PROXY: RefCell<Option<EventLoopProxy<CustomEvent>>> = const { RefCell::new(None) };
}

/// Keystrokes intercepted when the app never set its own.
const DEFAULT_ACCELERATORS: &[&str] = &["ctrl-tab", "ctrl-shift-tab"];

/// Sets the keystrokes taken from a focused page and dispatched to its window's keymap instead.
/// Keystrokes without Ctrl, Alt or Cmd, and the page's editing shortcuts, are never taken.
pub fn set_browser_accelerators(keystrokes: Vec<Keystroke>) {
    ACCELERATORS.with_borrow_mut(|accelerators| *accelerators = Some(keystrokes));
}

/// Lets intercepted keystrokes reach the event loop, which owns the app.
pub(in crate::windowing::winit) fn set_event_proxy(proxy: EventLoopProxy<CustomEvent>) {
    EVENT_PROXY.with_borrow_mut(|current| *current = Some(proxy));
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Modifiers {
    pub(super) ctrl: bool,
    pub(super) alt: bool,
    pub(super) shift: bool,
    pub(super) cmd: bool,
}

/// The keymap's keystroke for a Win32 virtual key, for the keys app shortcuts use. Shifted digits
/// depend on the keyboard layout, so they have none.
pub(super) fn keystroke_for_virtual_key(
    virtual_key: u32,
    modifiers: Modifiers,
) -> Option<Keystroke> {
    let key = match virtual_key {
        0x09 => "tab".to_owned(),
        0x21 => "pageup".to_owned(),
        0x22 => "pagedown".to_owned(),
        0x30..=0x39 if !modifiers.shift => char::from_u32(virtual_key)?.to_string(),
        0x41..=0x5A => {
            let letter = char::from_u32(virtual_key)?;
            if modifiers.shift {
                letter.to_string()
            } else {
                letter.to_ascii_lowercase().to_string()
            }
        }
        0x70..=0x87 => format!("f{}", virtual_key - 0x6F),
        _ => return None,
    };
    Some(Keystroke {
        ctrl: modifiers.ctrl,
        alt: modifiers.alt,
        shift: modifiers.shift,
        cmd: modifiers.cmd,
        meta: false,
        key,
    })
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

fn is_intercepted(keystroke: &Keystroke) -> bool {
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

fn is_key_down(virtual_key: VIRTUAL_KEY) -> bool {
    // The page's input is attached to this thread, but the asynchronous state also covers a
    // modifier pressed before the page took focus.
    unsafe { GetKeyState(virtual_key.0 as i32) < 0 || GetAsyncKeyState(virtual_key.0 as i32) < 0 }
}

fn current_modifiers() -> Modifiers {
    Modifiers {
        ctrl: is_key_down(VK_CONTROL),
        alt: is_key_down(VK_MENU),
        shift: is_key_down(VK_SHIFT),
        cmd: is_key_down(VK_LWIN) || is_key_down(VK_RWIN),
    }
}

/// Queues `keystroke` for the window hosting `host`. Returns whether it was queued.
fn forward(host: isize, keystroke: Keystroke) -> bool {
    EVENT_PROXY.with_borrow(|proxy| {
        proxy.as_ref().is_some_and(|proxy| {
            proxy
                .send_event(CustomEvent::UpdateUIApp(Box::new(move |ctx| {
                    dispatch_to_host(host, keystroke, ctx)
                })))
                .is_ok()
        })
    })
}

/// Returns keyboard focus to the host window, so it also sees the modifiers' release, then
/// dispatches the keystroke as if the window had received it.
fn dispatch_to_host(host: isize, keystroke: Keystroke, ctx: &mut AppContext) {
    let window = ctx.window_ids().find_map(|window_id| {
        let window = ctx.windows().platform_window(window_id)?;
        let parent = window
            .as_any()
            .downcast_ref::<Window>()?
            .browser_parent()
            .ok()?;
        (parent.0 as isize == host).then_some(window)
    });
    let Some(window) = window else {
        return;
    };
    unsafe {
        let _ = SetFocus(Some(HWND(host as *mut _)));
    }
    let key_without_modifiers = Some(keystroke.key.to_ascii_lowercase());
    (window.callbacks().event_callback)(
        Event::KeyDown {
            keystroke,
            chars: String::new(),
            details: KeyEventDetails {
                left_alt: false,
                right_alt: false,
                key_without_modifiers,
            },
            is_composing: false,
        },
        ctx,
    );
}

/// Takes intercepted keystrokes away from the page for the window hosting `host`. The handler
/// lives as long as the controller and holds nothing that keeps the page alive.
pub(super) fn intercept_app_shortcuts(
    controller: &ICoreWebView2Controller,
    host: HWND,
) -> Result<()> {
    let host = host.0 as isize;
    let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        unsafe { args.KeyEventKind(&mut kind)? };
        if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
            && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
        {
            return Ok(());
        }
        let mut virtual_key = 0;
        unsafe { args.VirtualKey(&mut virtual_key)? };
        if let Some(keystroke) = keystroke_for_virtual_key(virtual_key, current_modifiers())
            && is_intercepted(&keystroke)
            && forward(host, keystroke)
        {
            unsafe { args.SetHandled(true)? };
        }
        Ok(())
    }));
    let mut token = 0;
    unsafe { controller.add_AcceleratorKeyPressed(&handler, &mut token)? };
    Ok(())
}

#[cfg(test)]
#[path = "browser_accelerators_tests.rs"]
mod tests;
