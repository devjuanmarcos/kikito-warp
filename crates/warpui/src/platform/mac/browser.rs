//! macOS browser host, on the WebKit that ships with the system. Everything stays on the main
//! thread.
//!
//! WebKit has no DevTools endpoint and loads no Chrome extensions, so agents cannot drive these
//! pages. The commands the app itself sends are translated; see [`BrowserPage::devtools_command`].

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context as _, Result, bail};
use cocoa::base::id;
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use pathfinder_color::ColorU;
use serde_json::{Value, json};

use super::window::Window;
use crate::Event;
use crate::geometry::rect::RectF;
use crate::geometry::vector::Vector2F;
use crate::platform;

#[path = "../../windowing/winit/browser_extensions.rs"]
mod extensions;
pub use extensions::{EXTENSIONS_DIR, extension_folders};
#[path = "../../windowing/winit/browser_host.rs"]
mod host;
pub use host::{BrowserHosting, NativeBrowserRuntime, NativePageOutcome};
#[path = "browser_input.rs"]
mod input;
pub use input::BrowserInputSurface;
#[path = "../../windowing/winit/browser_navigation.rs"]
mod navigation;
pub use navigation::{BrowserNavigationState, BrowserNavigationStatus, BrowserProcessFailure};
use navigation::{Document, DocumentEvent, Mailbox, opens_as_tab};
#[path = "../../windowing/winit/browser_shortcuts.rs"]
mod shortcuts;
pub use shortcuts::set_browser_accelerators;

// Mirrors `WarpBrowserCommand` in browser.m.
const RELOAD: u32 = 0;
const BACK: u32 = 1;
const FORWARD: u32 = 2;
const STOP: u32 = 3;
const INSPECT: u32 = 4;

// Implemented in browser.m. Pages are `WarpBrowserPage` objects.
unsafe extern "C" {
    fn warp_browser_page_create(host_view: &NSView, context: *const c_void) -> *mut AnyObject;
    fn warp_browser_page_close(page: &AnyObject);
    fn warp_browser_page_load(page: &AnyObject, address: &NSString);
    fn warp_browser_page_run(page: &AnyObject, command: u32);
    fn warp_browser_page_set_bounds(page: &AnyObject, bounds: NSRect, visible: NSRect);
    fn warp_browser_page_backing_scale(page: &AnyObject) -> f64;
    fn warp_browser_page_set_hidden(page: &AnyObject, hidden: Bool);
    fn warp_browser_page_set_loading_color(page: &AnyObject, red: f64, green: f64, blue: f64);
    fn warp_browser_page_set_zoom(page: &AnyObject, zoom: f64);
    fn warp_browser_page_set_muted(page: &AnyObject, muted: Bool) -> Bool;
    fn warp_browser_page_is_playing_audio(page: &AnyObject) -> Bool;
    fn warp_browser_page_forward_event(page: &AnyObject, takes_keyboard: Bool) -> Bool;
    fn warp_browser_page_set_pointer_over(page: &AnyObject, over: Bool);
    fn warp_browser_page_focus(page: &AnyObject, takes_keyboard: Bool);
    fn warp_browser_page_evaluate(
        page: &AnyObject,
        body: &NSString,
        isolated: Bool,
        completion: *mut c_void,
    );
    fn warp_browser_page_url(page: &AnyObject) -> *mut NSString;
    fn warp_browser_page_title(page: &AnyObject) -> *mut NSString;
    fn warp_browser_page_can_go_back(page: &AnyObject) -> Bool;
    fn warp_browser_page_can_go_forward(page: &AnyObject) -> Bool;
}

type EvaluationSender = oneshot::Sender<Result<String, String>>;

/// Who follows the navigation of a page. The Objective-C page points here until it is closed.
#[derive(Default)]
struct PageEvents {
    observers: RefCell<Vec<Weak<RefCell<Mailbox>>>>,
    /// The navigation in progress or last finished, for observers that arrive later.
    last_navigation: RefCell<Option<BrowserNavigationStatus>>,
}

impl PageEvents {
    fn each(&self, notify: impl Fn(&mut Mailbox)) {
        let mut observers = self.observers.borrow_mut();
        observers.retain(|observer| observer.strong_count() > 0);
        for observer in observers.iter().filter_map(Weak::upgrade) {
            notify(&mut observer.borrow_mut());
        }
    }
}

fn read_string(string: *mut NSString) -> String {
    // SAFETY: `string` is null or a valid string.
    unsafe { Retained::retain(string) }.map_or_else(String::new, |string| string.to_string())
}

fn read_document(page: &AnyObject) -> Document {
    // SAFETY: `page` is a `WarpBrowserPage`.
    unsafe {
        Document {
            url: read_string(warp_browser_page_url(page)),
            title: read_string(warp_browser_page_title(page)),
            can_go_back: warp_browser_page_can_go_back(page).as_bool(),
            can_go_forward: warp_browser_page_can_go_forward(page).as_bool(),
        }
    }
}

/// `event` mirrors `WarpBrowserEvent` in browser.m.
#[unsafe(no_mangle)]
extern "C-unwind" fn warp_browser_page_event(
    page: &AnyObject,
    context: *const c_void,
    event: u32,
    navigation: u64,
    success: Bool,
    error: i32,
    address: *mut NSString,
) {
    // SAFETY: the page forgets its context when it is closed, which happens before `PageEvents` is
    // dropped.
    let events = unsafe { &*context.cast::<PageEvents>() };
    let publish = |kind: DocumentEvent, change: &dyn Fn(&mut BrowserNavigationState)| {
        events.each(|mailbox| {
            change(&mut mailbox.state);
            mailbox.publish(Ok(read_document(page)), kind);
        })
    };
    match event {
        0 => publish(DocumentEvent::Source, &|_| {}),
        1 => publish(DocumentEvent::Title, &|_| {}),
        2 => publish(DocumentEvent::Other, &|_| {}),
        3 => {
            let status = BrowserNavigationStatus::Starting { id: navigation };
            *events.last_navigation.borrow_mut() = Some(status.clone());
            publish(DocumentEvent::Other, &|state| {
                state.navigation = Some(status.clone());
                state.failure = None;
            })
        }
        4 => {
            let success = success.as_bool();
            *events.last_navigation.borrow_mut() = Some(BrowserNavigationStatus::Completed {
                id: navigation,
                success,
                web_error: error,
            });
            publish(DocumentEvent::Other, &|state| {
                state.complete(navigation, success, error);
            })
        }
        5 => publish(DocumentEvent::Other, &|state| state.close_requested = true),
        6 => events.each(|mailbox| mailbox.publish_failure(BrowserProcessFailure::Renderer)),
        7 => {
            let address = read_string(address);
            if opens_as_tab(&address) {
                events.each(|mailbox| mailbox.open_window(address.clone()));
            }
        }
        unknown => log::warn!("Unknown browser page event {unknown}"),
    }
}

/// Takes back the sender given to `warp_browser_page_evaluate`.
#[unsafe(no_mangle)]
extern "C-unwind" fn warp_browser_evaluated(
    completion: *mut c_void,
    result: *mut NSString,
    error: *mut NSString,
) {
    // SAFETY: `completion` came from `Box::into_raw` in `BrowserPage::evaluate` and WebKit answers
    // each evaluation once.
    let completion = unsafe { Box::from_raw(completion.cast::<EvaluationSender>()) };
    let answer = if error.is_null() {
        Ok(read_string(result))
    } else {
        Err(read_string(error))
    };
    // The caller may have given up waiting.
    let _ = completion.send(answer);
}

#[unsafe(no_mangle)]
extern "C-unwind" fn warp_browser_is_app_shortcut(event: id) -> Bool {
    // SAFETY: `event` is the key press AppKit is delivering.
    let event = unsafe { super::event::from_native(event, None, false) };
    Bool::new(matches!(
        event,
        Some(Event::KeyDown { keystroke, .. }) if shortcuts::is_intercepted(&keystroke)
    ))
}

/// The persistent storage of the app, shared by every project browser page.
#[derive(Clone)]
pub struct BrowserEnvironment;

impl BrowserEnvironment {
    /// WebKit keeps the storage in the app's own library folder, not in `profile_dir`.
    pub async fn create(profile_dir: &Path, debug_port: Option<u16>) -> Result<Self> {
        if !profile_dir.is_absolute() {
            bail!("browser profile directory must be absolute");
        }
        if debug_port.is_some() {
            log::info!("WebKit pages have no DevTools endpoint; agents cannot drive them");
        }
        Ok(Self)
    }

    /// Attaches a page to a live WarpUI window, below its surface.
    pub async fn attach(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
    ) -> Result<BrowserPage> {
        let page = self.attach_composed_hidden(parent, bounds, url).await?;
        page.set_visible(true)?;
        Ok(page)
    }

    pub async fn attach_composed_hidden(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
    ) -> Result<BrowserPage> {
        let host_view = parent
            .as_any()
            .downcast_ref::<Window>()
            .and_then(Window::host_view)
            .context("browser requires a native WarpUI window")?;
        let events = Rc::new(PageEvents::default());
        // SAFETY: the function returns an object the caller owns; `events` outlives the page's use
        // of it because the page is closed first.
        let native = unsafe {
            Retained::from_raw(warp_browser_page_create(
                &host_view,
                Rc::as_ptr(&events).cast(),
            ))
        }
        .context("WebKit did not create the page")?;
        static PAGES: AtomicU64 = AtomicU64::new(1);
        let page = BrowserPage {
            native,
            events,
            target: format!("webkit-{}", PAGES.fetch_add(1, Ordering::Relaxed)),
            visible: Cell::new(false),
            off_screen: Cell::new(false),
            button_down: Cell::new(false),
            keyboard_focus: Cell::new(false),
            pointer_over: Cell::new(false),
            layout_scale: Cell::new(None),
            closed: Cell::new(false),
        };
        page.set_bounds(bounds)?;
        page.navigate(url)?;
        Ok(page)
    }
}

pub struct BrowserPage {
    native: Retained<AnyObject>,
    events: Rc<PageEvents>,
    target: String,
    visible: Cell<bool>,
    /// Hidden for the user while an agent holds the page.
    off_screen: Cell<bool>,
    /// A left-button press forwarded to the page and not yet released.
    button_down: Cell<bool>,
    /// Keyboard focus was moved into the page by a forwarded press.
    keyboard_focus: Cell<bool>,
    pointer_over: Cell<bool>,
    /// Logical-to-physical scale of the scene that last painted the page. It includes the app's
    /// own zoom, which the window's backing scale does not.
    layout_scale: Cell<Option<f32>>,
    closed: Cell<bool>,
}

impl BrowserPage {
    fn ensure_open(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        Ok(())
    }

    fn run(&self, command: u32) -> Result<()> {
        self.ensure_open()?;
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_run(&self.native, command) };
        Ok(())
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    pub fn close(&self) -> Result<()> {
        if self.closed.get() {
            return Ok(());
        }
        self.set_visible(false)?;
        self.closed.set(true);
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_close(&self.native) };
        Ok(())
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        self.ensure_open()?;
        let parsed = url::Url::parse(url).context("invalid browser URL")?;
        if !matches!(parsed.scheme(), "http" | "https") && url != "about:blank" {
            bail!("unsupported browser URL scheme");
        }
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_load(&self.native, &NSString::from_str(parsed.as_str())) };
        Ok(())
    }

    /// Updates the content bounds in logical pixels relative to the host view.
    pub fn set_bounds(&self, bounds: RectF) -> Result<()> {
        self.set_viewport(bounds, Some(bounds))
    }

    /// Positions the page and clips it to the visible logical area of the window.
    pub fn set_viewport(&self, bounds: RectF, visible_bounds: Option<RectF>) -> Result<()> {
        self.ensure_open()?;
        // SAFETY: `native` is a `WarpBrowserPage`.
        let backing_scale = unsafe { warp_browser_page_backing_scale(&self.native) } as f32;
        let layout_scale = self.layout_scale.get().unwrap_or(backing_scale);
        let (bounds, visible) = points(bounds, visible_bounds, layout_scale, backing_scale)?;
        // SAFETY: as above.
        unsafe {
            warp_browser_page_set_bounds(&self.native, native_rect(bounds), native_rect(visible))
        };
        Ok(())
    }

    /// Records the scale of the scene that paints this page; see `layout_scale`.
    pub fn set_layout_scale(&self, scale: f32) {
        if scale.is_finite() && scale > 0. {
            self.layout_scale.set(Some(scale));
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible.get()
    }

    /// Repeating the current state is a no-op, so callers may resync visibility freely.
    pub fn set_visible(&self, visible: bool) -> Result<()> {
        self.ensure_open()?;
        self.off_screen.set(false);
        self.show(visible);
        Ok(())
    }

    fn show(&self, visible: bool) {
        if self.visible.replace(visible) == visible {
            return;
        }
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_set_hidden(&self.native, Bool::new(!visible)) };
        if !visible {
            self.set_pointer_over(false);
            self.button_down.set(false);
            // A hidden page must not keep receiving keystrokes meant for the host.
            if self.keyboard_focus.replace(false) {
                self.move_focus(false);
            }
        }
    }

    /// Hides the page like [`Self::set_visible`] does. WebKit slows hidden pages down, which costs
    /// nothing here because no agent can drive them.
    pub fn run_off_screen(&self) -> Result<()> {
        self.ensure_open()?;
        self.show(false);
        self.off_screen.set(true);
        Ok(())
    }

    pub fn is_off_screen(&self) -> bool {
        self.off_screen.get()
    }

    /// WebKit suspends hidden pages by itself. Resolves to whether this one may be.
    pub async fn suspend(&self) -> Result<bool> {
        self.ensure_open()?;
        Ok(!self.visible.get() && !self.is_playing_audio())
    }

    pub fn is_playing_audio(&self) -> bool {
        // SAFETY: `native` is a `WarpBrowserPage`.
        !self.closed.get() && unsafe { warp_browser_page_is_playing_audio(&self.native) }.as_bool()
    }

    /// Silences the page's audio, or lets it play again. Lasts as long as the page.
    pub fn set_muted(&self, muted: bool) -> Result<()> {
        self.ensure_open()?;
        // SAFETY: `native` is a `WarpBrowserPage`.
        let supported = unsafe { warp_browser_page_set_muted(&self.native, Bool::new(muted)) };
        anyhow::ensure!(supported.as_bool(), "this WebKit cannot mute pages");
        Ok(())
    }

    /// Pages show the background color until they paint, so nothing waits for a first frame.
    pub fn awaits_first_frame(&self) -> bool {
        false
    }

    pub async fn reveal_after_first_frame(&self) -> Result<()> {
        self.ensure_open()
    }

    /// Fills blank pages and the time before a page paints.
    pub fn set_background_color(&self, color: ColorU) -> Result<()> {
        self.ensure_open()?;
        let channel = |value: u8| f64::from(value) / 255.;
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe {
            warp_browser_page_set_loading_color(
                &self.native,
                channel(color.r),
                channel(color.g),
                channel(color.b),
            )
        };
        Ok(())
    }

    fn set_pointer_over(&self, over: bool) {
        if self.pointer_over.replace(over) != over {
            // SAFETY: `native` is a `WarpBrowserPage`.
            unsafe { warp_browser_page_set_pointer_over(&self.native, Bool::new(over)) };
        }
    }

    /// Gives the page the event being handled. Returns whether it pressed the left button.
    fn forward_event(&self, takes_keyboard: bool) -> bool {
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_forward_event(&self.native, Bool::new(takes_keyboard)) }
            .as_bool()
    }

    fn move_focus(&self, to_page: bool) {
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_focus(&self.native, Bool::new(to_page)) };
    }

    pub fn focus(&self) -> Result<()> {
        anyhow::ensure!(self.visible.get(), "browser page is hidden");
        self.move_focus(true);
        self.keyboard_focus.set(true);
        Ok(())
    }

    /// Returns keyboard input to the owning WarpUI window after a host interaction.
    pub fn focus_parent(&self) -> Result<()> {
        self.ensure_open()?;
        self.keyboard_focus.set(false);
        self.move_focus(false);
        Ok(())
    }

    pub fn reload(&self) -> Result<()> {
        self.run(RELOAD)
    }

    pub fn go_back(&self) -> Result<()> {
        // SAFETY: `native` is a `WarpBrowserPage`.
        let available = unsafe { warp_browser_page_can_go_back(&self.native) }.as_bool();
        anyhow::ensure!(available, "browser has no previous history entry");
        self.run(BACK)
    }

    pub fn go_forward(&self) -> Result<()> {
        // SAFETY: `native` is a `WarpBrowserPage`.
        let available = unsafe { warp_browser_page_can_go_forward(&self.native) }.as_bool();
        anyhow::ensure!(available, "browser has no next history entry");
        self.run(FORWARD)
    }

    pub fn stop(&self) -> Result<()> {
        self.run(STOP)
    }

    pub fn open_dev_tools(&self) -> Result<()> {
        self.run(INSPECT)
    }

    /// An identity for the page, unique in this run. It is not a DevTools target.
    pub async fn devtools_target_id(&self) -> Result<String> {
        Ok(self.target.clone())
    }

    /// Runs `body` as an async function and returns what it resolves to, as JSON.
    async fn evaluate(&self, body: &str, isolated: bool) -> Result<Value> {
        self.ensure_open()?;
        let (sender, answer) = oneshot::channel::<Result<String, String>>();
        let sender: Box<EvaluationSender> = Box::new(sender);
        // SAFETY: `native` is a `WarpBrowserPage`, which hands the sender to
        // `warp_browser_evaluated` once.
        unsafe {
            warp_browser_page_evaluate(
                &self.native,
                &NSString::from_str(body),
                Bool::new(isolated),
                Box::into_raw(sender).cast(),
            )
        };
        let answer = answer
            .await
            .context("browser evaluation callback dropped")?
            .map_err(|error| anyhow::anyhow!("script failed in the page: {error}"))?;
        serde_json::from_str(&answer).context("the page answered with something else than JSON")
    }

    /// Evaluates `expression` with the DOM of the page but in a JavaScript world of its own, whose
    /// functions the page cannot replace. Waits for a promise it returns, and answers like
    /// `Runtime.evaluate` does.
    pub async fn evaluate_isolated(&self, expression: &str) -> Result<String> {
        let value = self.evaluate(&function_body(expression), true).await?;
        Ok(evaluation_answer(value))
    }

    /// Carries out the DevTools Protocol commands the app uses and refuses the others.
    pub async fn devtools_command(&self, method: &str, params: &str) -> Result<String> {
        let params: Value = serde_json::from_str(params).context("invalid DevTools parameters")?;
        if method == "Runtime.evaluate" {
            let expression = params["expression"]
                .as_str()
                .context("Runtime.evaluate needs an expression")?;
            let value = self.evaluate(&function_body(expression), false).await?;
            return Ok(evaluation_answer(value));
        }
        self.emulate(method, &params)?;
        Ok("{}".to_owned())
    }

    /// Sends a command of [`Self::devtools_command`] without waiting for its result.
    pub fn send_devtools_command(&self, method: &str, params: &str) -> Result<()> {
        self.ensure_open()?;
        let params: Value = serde_json::from_str(params).context("invalid DevTools parameters")?;
        if method != "Runtime.evaluate" {
            return self.emulate(method, &params);
        }
        let expression = params["expression"]
            .as_str()
            .context("Runtime.evaluate needs an expression")?;
        let (sender, _) = oneshot::channel::<Result<String, String>>();
        let sender: Box<EvaluationSender> = Box::new(sender);
        // SAFETY: as in `evaluate`.
        unsafe {
            warp_browser_page_evaluate(
                &self.native,
                &NSString::from_str(&function_body(expression)),
                Bool::NO,
                Box::into_raw(sender).cast(),
            )
        };
        Ok(())
    }

    /// The host already gives the page an area of the emulated size times `scale`, so zooming by
    /// that scale lays it out at the emulated size. Pixel density and touch have no equivalent.
    fn emulate(&self, method: &str, params: &Value) -> Result<()> {
        self.ensure_open()?;
        let zoom = match method {
            "Emulation.setDeviceMetricsOverride" => params["scale"]
                .as_f64()
                .filter(|scale| scale.is_finite() && *scale > 0.)
                .context("the emulated scale is invalid")?,
            "Emulation.clearDeviceMetricsOverride" => 1.,
            "Emulation.setTouchEmulationEnabled" => return Ok(()),
            _ => bail!("{method} is not available in WebKit"),
        };
        // SAFETY: `native` is a `WarpBrowserPage`.
        unsafe { warp_browser_page_set_zoom(&self.native, zoom) };
        Ok(())
    }

    pub fn observe_navigation(&self) -> Result<BrowserNavigationObserver> {
        self.observe(false)
    }

    /// Observes before dispatch, without treating the previous document as the requested one.
    pub fn navigate_observed(&self, url: &str) -> Result<BrowserNavigationObserver> {
        let observer = self.observe(true)?;
        self.navigate(url)?;
        Ok(observer)
    }

    fn observe(&self, awaiting_source: bool) -> Result<BrowserNavigationObserver> {
        self.ensure_open()?;
        let (mut mailbox, wake) = Mailbox::new(awaiting_source);
        if !awaiting_source {
            mailbox.state.navigation = self.events.last_navigation.borrow().clone();
        }
        mailbox.publish(Ok(read_document(&self.native)), DocumentEvent::Other);
        let mailbox = Rc::new(RefCell::new(mailbox));
        self.events
            .observers
            .borrow_mut()
            .push(Rc::downgrade(&mailbox));
        Ok(BrowserNavigationObserver { mailbox, wake })
    }
}

impl Drop for BrowserPage {
    fn drop(&mut self) {
        // The Objective-C page must forget `events` before they are released.
        let _ = self.close();
    }
}

/// Coalesced state of a page, consumed asynchronously on the main thread.
pub struct BrowserNavigationObserver {
    mailbox: Rc<RefCell<Mailbox>>,
    wake: mpsc::Receiver<()>,
}

impl BrowserNavigationObserver {
    pub async fn next(&mut self) -> Option<Result<BrowserNavigationState, String>> {
        self.wake.next().await?;
        Some(self.mailbox.borrow().latest.clone())
    }

    /// Addresses the page asked to open in new windows since the last call.
    pub fn take_new_windows(&mut self) -> Vec<String> {
        self.mailbox.borrow_mut().new_windows.drain(..).collect()
    }
}

/// Wraps an expression, which may end like a statement and hold line comments.
fn function_body(expression: &str) -> String {
    let expression = expression.trim_end().trim_end_matches(';');
    format!(
        "const value = await (\n{expression}\n);\n\
         return value === undefined ? null : JSON.stringify(value);"
    )
}

fn evaluation_answer(value: Value) -> String {
    json!({ "result": { "value": value } }).to_string()
}

/// Logical bounds in points of the window, with the part to show clipped to the page.
fn points(
    bounds: RectF,
    visible: Option<RectF>,
    layout_scale: f32,
    backing_scale: f32,
) -> Result<(RectF, RectF)> {
    let scale = layout_scale / backing_scale;
    anyhow::ensure!(scale.is_finite() && scale > 0., "invalid browser scale");
    for rect in std::iter::once(bounds).chain(visible) {
        anyhow::ensure!(
            rect.width() >= 0.
                && rect.height() >= 0.
                && [rect.origin_x(), rect.origin_y(), rect.max_x(), rect.max_y()]
                    .iter()
                    .all(|edge| edge.is_finite()),
            "invalid browser bounds"
        );
    }
    // Edges fall on whole pixels, where the hole in the host surface ends too.
    let snap = |rect: RectF| {
        let edge = |value: f32| (value * layout_scale).round() / backing_scale;
        RectF::from_points(
            Vector2F::new(edge(rect.origin_x()), edge(rect.origin_y())),
            Vector2F::new(edge(rect.max_x()), edge(rect.max_y())),
        )
    };
    let page = snap(bounds);
    let visible = visible
        .and_then(|visible| bounds.intersection(visible))
        .map(snap)
        .unwrap_or_else(|| RectF::new(page.origin(), Vector2F::zero()));
    Ok((page, visible))
}

fn native_rect(rect: RectF) -> NSRect {
    NSRect::new(
        NSPoint::new(f64::from(rect.origin_x()), f64::from(rect.origin_y())),
        NSSize::new(f64::from(rect.width()), f64::from(rect.height())),
    )
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
