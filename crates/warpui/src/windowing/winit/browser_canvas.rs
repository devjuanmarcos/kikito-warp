//! The color behind pages that set none. The host's theme color avoids a white flash while a document
//! loads, but pages written for a white canvas would have black text on it, so loaded ones get white
//! like in any other browser.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use anyhow::Result;
use pathfinder_color::ColorU;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2Controller, ICoreWebView2Controller2,
};
use webview2_com::{ContentLoadingEventHandler, DOMContentLoadedEventHandler, take_pwstr};
use windows::core::{Interface, PWSTR};

use super::webview_color;

pub(super) struct PageCanvas {
    /// Released when the page closes, because the event handlers keep this value alive.
    controller: RefCell<Option<ICoreWebView2Controller>>,
    loading_color: Cell<Option<ColorU>>,
    document_loaded: Cell<bool>,
}

impl PageCanvas {
    pub(super) fn new(controller: &ICoreWebView2Controller) -> Rc<Self> {
        Rc::new(Self {
            controller: RefCell::new(Some(controller.clone())),
            loading_color: Cell::new(None),
            document_loaded: Cell::new(false),
        })
    }

    pub(super) fn follow_documents(self: &Rc<Self>, webview: &ICoreWebView2) -> Result<()> {
        let mut token = 0;
        let canvas = self.clone();
        let handler = ContentLoadingEventHandler::create(Box::new(move |_, _| {
            canvas.document_changed(false);
            Ok(())
        }));
        unsafe { webview.add_ContentLoading(&handler, &mut token)? };

        let canvas = self.clone();
        let handler = DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
            if let Some(webview) = sender {
                let mut source = PWSTR::null();
                unsafe { webview.Source(&mut source)? };
                canvas.document_changed(take_pwstr(source) != "about:blank");
            }
            Ok(())
        }));
        let webview: ICoreWebView2_2 = webview.cast()?;
        unsafe { webview.add_DOMContentLoaded(&handler, &mut token)? };
        Ok(())
    }

    pub(super) fn set_loading_color(&self, color: ColorU) -> Result<()> {
        self.loading_color.set(Some(color));
        self.apply()
    }

    pub(super) fn release(&self) {
        self.controller.take();
    }

    fn document_changed(&self, loaded: bool) {
        self.document_loaded.set(loaded);
        if let Err(error) = self.apply() {
            log::warn!("Failed to set browser page background: {error:#}");
        }
    }

    fn apply(&self) -> Result<()> {
        let color = canvas_color(self.loading_color.get(), self.document_loaded.get());
        if let (Some(color), Some(controller)) = (color, self.controller.borrow().as_ref()) {
            let controller: ICoreWebView2Controller2 = controller.cast()?;
            unsafe { controller.SetDefaultBackgroundColor(webview_color(color))? };
        }
        Ok(())
    }
}

/// Nothing changes until the host picks a color.
fn canvas_color(loading_color: Option<ColorU>, document_loaded: bool) -> Option<ColorU> {
    loading_color.map(|color| {
        if document_loaded {
            ColorU::white()
        } else {
            color
        }
    })
}

#[cfg(test)]
#[path = "browser_canvas_tests.rs"]
mod tests;
