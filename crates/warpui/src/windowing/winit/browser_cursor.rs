use std::cell::Cell;
use std::rc::Rc;

use anyhow::Result;
use webview2_com::CursorChangedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CompositionController;
use winit::window::CursorIcon;

// Win32 `IDC_*` resource IDs, which `windows` only exposes as `PCWSTR` pseudo-pointers.
const IDC_ARROW: u32 = 32512;
const IDC_IBEAM: u32 = 32513;
const IDC_WAIT: u32 = 32514;
const IDC_CROSS: u32 = 32515;
const IDC_SIZENWSE: u32 = 32642;
const IDC_SIZENESW: u32 = 32643;
const IDC_SIZEWE: u32 = 32644;
const IDC_SIZENS: u32 = 32645;
const IDC_SIZEALL: u32 = 32646;
const IDC_NO: u32 = 32648;
const IDC_HAND: u32 = 32649;
const IDC_APPSTARTING: u32 = 32650;
const IDC_HELP: u32 = 32651;

/// Maps a WebView2 `SystemCursorId` to the icon applied to the host window. ID 0 (a page-defined
/// CSS cursor) and IDs without a winit equivalent fall back to the arrow.
pub(super) fn cursor_icon(system_cursor_id: u32) -> CursorIcon {
    match system_cursor_id {
        IDC_ARROW => CursorIcon::Default,
        IDC_IBEAM => CursorIcon::Text,
        IDC_WAIT => CursorIcon::Wait,
        IDC_CROSS => CursorIcon::Crosshair,
        IDC_SIZENWSE => CursorIcon::NwseResize,
        IDC_SIZENESW => CursorIcon::NeswResize,
        IDC_SIZEWE => CursorIcon::EwResize,
        IDC_SIZENS => CursorIcon::NsResize,
        IDC_SIZEALL => CursorIcon::Move,
        IDC_NO => CursorIcon::NotAllowed,
        IDC_HAND => CursorIcon::Pointer,
        IDC_APPSTARTING => CursorIcon::Progress,
        IDC_HELP => CursorIcon::Help,
        _ => CursorIcon::Default,
    }
}

/// Tracks the cursor a composed page requests for the pointer position last sent to it.
pub(super) struct BrowserCursorObserver {
    controller: ICoreWebView2CompositionController,
    token: i64,
    cursor: Rc<Cell<CursorIcon>>,
}

impl BrowserCursorObserver {
    /// `on_change` runs on the controller's STA thread after the new cursor is recorded. It must
    /// not own the page or this observer, which would keep the controller alive through its own
    /// handler.
    pub(super) fn observe(
        controller: &ICoreWebView2CompositionController,
        on_change: impl Fn(CursorIcon) + 'static,
    ) -> Result<Self> {
        let cursor = Rc::new(Cell::new(CursorIcon::Default));
        let latest = cursor.clone();
        let handler = CursorChangedEventHandler::create(Box::new(move |sender, _args| {
            if let Some(controller) = sender {
                let mut id = 0;
                unsafe { controller.SystemCursorId(&mut id)? };
                let icon = cursor_icon(id);
                latest.set(icon);
                on_change(icon);
            }
            Ok(())
        }));
        let mut token = 0;
        unsafe { controller.add_CursorChanged(&handler, &mut token)? };
        Ok(Self {
            controller: controller.clone(),
            token,
            cursor,
        })
    }

    pub(super) fn cursor(&self) -> CursorIcon {
        self.cursor.get()
    }
}

impl Drop for BrowserCursorObserver {
    fn drop(&mut self) {
        unsafe {
            let _ = self.controller.remove_CursorChanged(self.token);
        }
    }
}

#[cfg(test)]
#[path = "browser_cursor_tests.rs"]
mod tests;
