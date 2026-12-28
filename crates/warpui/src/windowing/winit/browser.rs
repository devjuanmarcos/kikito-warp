//! Windows browser host. Controllers and callbacks stay on the window's STA thread.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use futures::channel::oneshot;
use pathfinder_color::ColorU;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL, COREWEBVIEW2_COLOR,
    COREWEBVIEW2_MOUSE_EVENT_KIND, COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2_3, ICoreWebView2_8,
    ICoreWebView2CompositionController, ICoreWebView2Controller, ICoreWebView2Environment,
    ICoreWebView2Environment3, ICoreWebView2Environment5, ICoreWebView2EnvironmentOptions,
    ICoreWebView2EnvironmentOptions6,
};
use webview2_com::{
    BrowserProcessExitedEventHandler, CallDevToolsProtocolMethodCompletedHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    TrySuspendCompletedHandler,
};
use windows::Win32::Foundation::{E_POINTER, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR};
use winit::window::CursorIcon;

use super::window::Window;
use super::windows::browser_composition::{BrowserComposition, BrowserVisual};
use crate::r#async::{FutureExt as _, Timer};
use crate::geometry::rect::RectF;
use crate::geometry::vector::Vector2F;
use crate::platform;

#[path = "browser_input.rs"]
mod input;
pub use input::BrowserInputSurface;
#[path = "browser_devtools.rs"]
mod devtools;
#[path = "browser_extensions.rs"]
mod extensions;
pub use extensions::{EXTENSIONS_DIR, extension_folders};
#[path = "browser_host.rs"]
mod host;
pub use host::{BrowserHosting, NativeBrowserRuntime, NativePageOutcome};
#[path = "browser_cursor.rs"]
mod cursor;
#[path = "browser_events.rs"]
mod events;
pub use events::BrowserNavigationObserver;
#[path = "browser_navigation.rs"]
mod navigation;
pub use navigation::{BrowserNavigationState, BrowserNavigationStatus, BrowserProcessFailure};
#[path = "browser_shortcuts.rs"]
mod shortcuts;
pub use shortcuts::set_browser_accelerators;
#[path = "browser_accelerators.rs"]
mod accelerators;
#[path = "browser_canvas.rs"]
mod canvas;
pub(super) use accelerators::set_event_proxy;

/// How long a window may take to change its renderer to DX12 before a page opens.
const RENDERER_CHANGE_TIMEOUT: Duration = Duration::from_secs(3);
const RENDERER_CHANGE_INTERVAL: Duration = Duration::from_millis(100);
/// How long a newly shown page may stay off screen while waiting for its first frame.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_millis(750);

/// Two animation frames resolve only after the renderer has committed a frame of the document.
const FIRST_FRAME_PROBE: &str = r#"{"expression":"new Promise(r => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))","awaitPromise":true,"returnByValue":true}"#;

/// A shared persistent profile, reused by every project browser page.
#[derive(Clone)]
pub struct BrowserEnvironment {
    inner: Rc<ICoreWebView2Environment>,
    pointer_owner: Rc<input::PointerOwner<CompositionPage>>,
}

/// Register before closing the last controller; await while the STA event loop is running.
pub struct BrowserExitObserver {
    environment: ICoreWebView2Environment5,
    token: i64,
    completion: oneshot::Receiver<bool>,
}

impl BrowserExitObserver {
    pub async fn wait(&mut self) -> Result<()> {
        anyhow::ensure!(
            (&mut self.completion)
                .await
                .context("browser exit callback dropped")?,
            "browser process exited abnormally"
        );
        Ok(())
    }
}

impl Drop for BrowserExitObserver {
    fn drop(&mut self) {
        unsafe {
            let _ = self.environment.remove_BrowserProcessExited(self.token);
        }
    }
}

impl BrowserEnvironment {
    /// Creates a browser environment on the UI thread. `debug_port` exposes the DevTools endpoint on
    /// loopback only; `Some(0)` picks a free port and records it in the profile's `DevToolsActivePort`
    /// file, which is how the Kikito MCP server finds it.
    pub async fn create(profile_dir: &Path, debug_port: Option<u16>) -> Result<Self> {
        if !profile_dir.is_absolute() {
            bail!("browser profile directory must be absolute");
        }
        std::fs::create_dir_all(profile_dir).context("create browser profile directory")?;
        let profile = HSTRING::from(profile_dir.as_os_str());
        let options: ICoreWebView2EnvironmentOptions =
            CoreWebView2EnvironmentOptions::default().into();
        let mut arguments = Vec::new();
        if let Some(port) = debug_port {
            let port = match port {
                0 => devtools::agent_port(profile_dir)?,
                port => port,
            };
            arguments.push(format!(
                "--remote-debugging-port={port} --remote-debugging-address=127.0.0.1"
            ));
        }
        let extensions = profile_dir
            .parent()
            .map(|data| extension_folders(&data.join(EXTENSIONS_DIR)))
            .unwrap_or_default();
        if !extensions.is_empty() {
            // `ICoreWebView2Profile7::AddBrowserExtension` never completes for pages hosted in a
            // composition controller, so unpacked extensions are loaded at browser start instead.
            let folders = extensions
                .iter()
                .map(|folder| folder.display().to_string())
                .collect::<Vec<_>>()
                .join(",");
            arguments.push(format!("--load-extension=\"{folders}\""));
            options
                .cast::<ICoreWebView2EnvironmentOptions6>()
                .and_then(|options| unsafe { options.SetAreBrowserExtensionsEnabled(true) })
                .context("enable browser extensions")?;
        }
        if !arguments.is_empty() {
            let arguments = HSTRING::from(arguments.join(" "));
            unsafe { options.SetAdditionalBrowserArguments(PCWSTR(arguments.as_ptr()))? };
        }
        let (tx, rx) = oneshot::channel();
        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                let _ = tx.send(result.and_then(|()| {
                    environment.ok_or_else(|| windows::core::Error::from(E_POINTER))
                }));
                Ok(())
            },
        ));
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(profile.as_ptr()),
                &options,
                &handler,
            )?;
        }
        Ok(Self {
            pointer_owner: Rc::default(),
            inner: Rc::new(
                rx.await
                    .context("browser initialization callback dropped")??,
            ),
        })
    }

    /// Attaches a page to a live WarpUI window, without creating another profile.
    pub async fn attach(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
    ) -> Result<BrowserPage> {
        let window = parent
            .as_any()
            .downcast_ref::<Window>()
            .context("browser requires a native WarpUI window")?;
        let hwnd = window.browser_parent()?;
        let (tx, rx) = oneshot::channel();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                let result = result
                    .and_then(|()| controller.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                if let Err(Ok(controller)) = tx.send(result) {
                    unsafe { controller.Close()? };
                }
                Ok(())
            },
        ));
        unsafe { self.inner.CreateCoreWebView2Controller(hwnd, &handler)? };
        let controller = rx.await.context("browser controller callback dropped")??;
        self.finish_attach(parent, bounds, url, controller, None, true)
    }

    /// Uses the window's shared DirectComposition tree, with the WarpUI surface above web content.
    pub async fn attach_composed(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
    ) -> Result<BrowserPage> {
        self.attach_composed_inner(parent, bounds, url, true).await
    }

    pub async fn attach_composed_hidden(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
    ) -> Result<BrowserPage> {
        self.attach_composed_inner(parent, bounds, url, false).await
    }

    async fn attach_composed_inner(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
        visible: bool,
    ) -> Result<BrowserPage> {
        let window = parent
            .as_any()
            .downcast_ref::<Window>()
            .context("browser requires a native WarpUI window")?;
        let hwnd = window.browser_parent()?;
        let composition = composition_of(window).await?;
        let environment: ICoreWebView2Environment3 = self.inner.cast()?;
        let (tx, rx) = oneshot::channel();
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                let result = result
                    .and_then(|()| controller.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                if let Err(Ok(controller)) = tx.send(result) {
                    unsafe { controller.cast::<ICoreWebView2Controller>()?.Close()? };
                }
                Ok(())
            },
        ));
        unsafe { environment.CreateCoreWebView2CompositionController(hwnd, &handler)? };
        let controller = rx.await.context("browser composition callback dropped")??;
        let base: ICoreWebView2Controller = controller.cast()?;
        if !visible && let Err(error) = unsafe { base.SetIsVisible(false) } {
            let _ = unsafe { base.Close() };
            return Err(error.into());
        }
        let visual = match composition.page() {
            Ok(visual) => visual,
            Err(error) => {
                let _ = unsafe { base.Close() };
                return Err(error);
            }
        };
        if let Err(error) = unsafe { controller.SetRootVisualTarget(&visual.visual) }
            .and_then(|()| composition.commit())
        {
            let _ = unsafe { base.Close() };
            return Err(error.into());
        }
        let hovered = Rc::new(Cell::new(false));
        let cursor = {
            let hovered = hovered.clone();
            let parent: Weak<dyn platform::Window> = Rc::downgrade(&parent);
            cursor::BrowserCursorObserver::observe(&controller, move |icon| {
                if hovered.get()
                    && let Some(parent) = parent.upgrade()
                    && let Some(window) = parent.as_any().downcast_ref::<Window>()
                {
                    window.set_browser_cursor(icon);
                }
            })
        };
        let cursor = match cursor {
            Ok(cursor) => Some(cursor),
            Err(error) => {
                log::warn!("Browser page cursor updates are unavailable: {error:#}");
                None
            }
        };
        self.finish_attach(
            parent,
            bounds,
            url,
            base,
            Some(Rc::new(CompositionPage {
                controller,
                visual,
                cursor,
                hovered,
            })),
            visible,
        )
    }

    fn finish_attach(
        &self,
        parent: Rc<dyn platform::Window>,
        bounds: RectF,
        url: &str,
        controller: ICoreWebView2Controller,
        composition: Option<Rc<CompositionPage>>,
        visible: bool,
    ) -> Result<BrowserPage> {
        let webview = match unsafe { controller.CoreWebView2() } {
            Ok(webview) => webview,
            Err(error) => {
                let _ = unsafe { controller.Close() };
                return Err(error.into());
            }
        };
        if let Err(error) = parent
            .as_any()
            .downcast_ref::<Window>()
            .context("browser requires a native WarpUI window")
            .and_then(Window::browser_parent)
            .and_then(|host| accelerators::intercept_app_shortcuts(&controller, host))
        {
            log::warn!("App shortcuts are unavailable while a browser page has focus: {error:#}");
        }
        let canvas = canvas::PageCanvas::new(&controller);
        if let Err(error) = canvas.follow_documents(&webview) {
            log::warn!("Pages keep the themed background once loaded: {error:#}");
        }
        let page = BrowserPage {
            controller,
            webview,
            parent,
            composition,
            visible: Cell::new(false),
            applied_visibility: Cell::new(None),
            off_screen: Cell::new(false),
            wheel_remainder: Cell::new(Vector2F::zero()),
            button_down: Cell::new(false),
            keyboard_focus: Cell::new(false),
            layout_scale: Cell::new(None),
            controller_bounds: Cell::new(None),
            background: Cell::new(None),
            canvas,
            first_frame: Cell::new(false),
            closed: Cell::new(false),
            _environment: self.clone(),
        };
        page.set_bounds(bounds)?;
        // Remote content must never acquire a privileged bridge into the terminal.
        unsafe {
            let settings = page.webview.Settings()?;
            settings.SetAreHostObjectsAllowed(false)?;
            settings.SetIsWebMessageEnabled(false)?;
        }
        page.navigate(url)?;
        page.set_visible(visible)?;
        Ok(page)
    }
}

/// A page controller bound to its parent window and shared browser environment.
pub struct BrowserPage {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    parent: Rc<dyn platform::Window>,
    composition: Option<Rc<CompositionPage>>,
    visible: Cell<bool>,
    /// The visibility last applied to the controller, unknown until the first change.
    applied_visibility: Cell<Option<bool>>,
    /// The page runs and paints as if shown, but its content stays out of the scene.
    off_screen: Cell<bool>,
    wheel_remainder: Cell<Vector2F>,
    /// A left-button press forwarded to the page and not yet released.
    button_down: Cell<bool>,
    /// Keyboard focus was moved into the page by a forwarded press.
    keyboard_focus: Cell<bool>,
    /// Logical-to-physical scale of the scene that last painted the page. It includes the app's
    /// own zoom, which the window's DPI scale does not.
    layout_scale: Cell<Option<f32>>,
    controller_bounds: Cell<Option<RECT>>,
    /// The color last applied to the controller's default background.
    background: Cell<Option<ColorU>>,
    canvas: Rc<canvas::PageCanvas>,
    /// The page composed a frame while its controller was shown. Until then a composed page stays
    /// out of the visual tree, because a fresh WebView2 surface holds stale or uninitialized
    /// pixels.
    first_frame: Cell<bool>,
    closed: Cell<bool>,
    _environment: BrowserEnvironment,
}

struct CompositionPage {
    controller: ICoreWebView2CompositionController,
    visual: BrowserVisual,
    cursor: Option<cursor::BrowserCursorObserver>,
    /// The pointer is over this page, so the cursor it asks for belongs on the window.
    hovered: Rc<Cell<bool>>,
}

impl BrowserPage {
    /// Observes resource release for this page's current browser process.
    pub fn observe_browser_exit(&self) -> Result<BrowserExitObserver> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let process_id = self.browser_process_id()?;
        let environment = self
            ._environment
            .inner
            .cast::<ICoreWebView2Environment5>()?;
        let (tx, completion) = oneshot::channel();
        let tx = RefCell::new(Some(tx));
        let handler = BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut exited_id = 0;
                unsafe { args.BrowserProcessId(&mut exited_id)? };
                if exited_id == process_id {
                    let mut kind = COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL;
                    unsafe { args.BrowserProcessExitKind(&mut kind)? };
                    if let Some(tx) = tx.borrow_mut().take() {
                        let _ = tx.send(kind == COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND_NORMAL);
                    }
                }
            }
            Ok(())
        }));
        let mut token = 0;
        unsafe { environment.add_BrowserProcessExited(&handler, &mut token)? };
        Ok(BrowserExitObserver {
            environment,
            token,
            completion,
        })
    }

    /// The pointer moved over the page: show the cursor the page last asked for.
    pub(super) fn pointer_entered(&self) {
        if let Some(composition) = &self.composition {
            composition.hovered.set(true);
            if let Some(cursor) = &composition.cursor {
                self.apply_cursor(cursor.cursor());
            }
        }
    }

    /// The pointer left the page: the WarpUI element underneath sets its own cursor from now on.
    pub(super) fn pointer_left(&self) {
        if let Some(composition) = &self.composition
            && composition.hovered.replace(false)
        {
            self.apply_cursor(CursorIcon::Default);
        }
    }

    fn apply_cursor(&self, icon: CursorIcon) {
        if let Some(window) = self.parent.as_any().downcast_ref::<Window>() {
            window.set_browser_cursor(icon);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.get()
    }

    pub fn close(&self) -> Result<()> {
        self.pointer_left();
        self.visible.set(false);
        self.button_down.set(false);
        let focus = if self.keyboard_focus.replace(false) {
            self.focus_parent()
        } else {
            Ok(())
        };
        let visibility = if let Some(composition) = &self.composition {
            self._environment.pointer_owner.leave(composition);
            composition.visual.set_visible(false)
        } else {
            Ok(())
        };
        if !self.closed.get() {
            unsafe { self.controller.Close()? };
            self.canvas.release();
            self.closed.set(true);
        }
        visibility.and(focus)
    }
    pub fn navigate(&self, url: &str) -> Result<()> {
        let parsed = url::Url::parse(url).context("invalid browser URL")?;
        if !matches!(parsed.scheme(), "http" | "https") && url != "about:blank" {
            bail!("unsupported browser URL scheme");
        }
        let url = HSTRING::from(parsed.as_str());
        unsafe { self.webview.Navigate(PCWSTR(url.as_ptr()))? };
        Ok(())
    }

    /// Updates the content bounds in logical pixels relative to the parent client area.
    pub fn set_bounds(&self, bounds: RectF) -> Result<()> {
        self.update_viewport(bounds, Some(bounds))
    }

    /// Positions composed content and clips it to the visible logical area in the parent window.
    pub fn set_viewport(&self, bounds: RectF, visible_bounds: Option<RectF>) -> Result<()> {
        anyhow::ensure!(
            self.is_composed(),
            "viewport clipping requires a composed browser page"
        );
        self.update_viewport(bounds, visible_bounds)
    }

    /// Records the scale of the scene that paints this page; see `layout_scale`.
    pub fn set_layout_scale(&self, scale: f32) {
        if scale.is_finite() && scale > 0. {
            self.layout_scale.set(Some(scale));
        }
    }

    fn scale(&self) -> f32 {
        self.layout_scale
            .get()
            .unwrap_or_else(|| self.parent.backing_scale_factor())
    }

    fn update_viewport(&self, bounds: RectF, visible_bounds: Option<RectF>) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let scale = self.scale();
        let (rect, clip) = physical_viewport(bounds, visible_bounds, scale)?;
        if self.controller_bounds.get() != Some(rect) {
            unsafe { self.controller.SetBounds(rect)? };
            self.controller_bounds.set(Some(rect));
        }
        if let Some(composition) = &self.composition {
            let size = Vector2F::new(
                (rect.right - rect.left) as f32,
                (rect.bottom - rect.top) as f32,
            );
            composition.visual.set_viewport(
                RectF::new(Vector2F::new(rect.left as f32, rect.top as f32), size),
                clip,
            )?;
        }
        Ok(())
    }

    pub fn is_visible(&self) -> bool {
        self.visible.get()
    }

    /// Repeating the current state is a no-op, so callers may resync visibility freely.
    pub fn set_visible(&self, visible: bool) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        if !self.off_screen.replace(false) && self.applied_visibility.get() == Some(visible) {
            return Ok(());
        }
        if visible {
            // Showing a page also resumes it, but an explicit resume restarts timers and rendering
            // before the controller asks for a frame.
            if let Err(error) = self.resume() {
                log::debug!("Failed to resume browser page: {error:#}");
            }
            unsafe { self.controller.SetIsVisible(true)? };
            self.applied_visibility.set(Some(true));
            if self.composition.is_none() || self.first_frame.get() {
                self.reveal()?;
            }
            return Ok(());
        }
        // WebView2 may drop its rendered frame once hidden; the visual leaves the tree first so
        // that blank frame is never composed.
        self.leave_scene()?;
        unsafe { self.controller.SetIsVisible(false)? };
        self.applied_visibility.set(Some(false));
        // A hidden page must not keep receiving keystrokes meant for the host. Hiding comes first
        // so a failed focus change cannot leave the content on screen.
        if self.keyboard_focus.replace(false) {
            self.focus_parent()?;
        }
        Ok(())
    }

    /// Takes the page off the screen while it keeps running timers and painting frames, so an agent
    /// can work on it and capture it without the user seeing it. Lasts until [`Self::set_visible`].
    pub fn run_off_screen(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        anyhow::ensure!(
            self.is_composed(),
            "running off screen requires a composed browser page"
        );
        if self.off_screen.get() {
            return Ok(());
        }
        self.leave_scene()?;
        if let Err(error) = self.resume() {
            log::debug!("Failed to resume browser page: {error:#}");
        }
        unsafe { self.controller.SetIsVisible(true)? };
        self.applied_visibility.set(Some(true));
        self.off_screen.set(true);
        if self.keyboard_focus.replace(false) {
            self.focus_parent()?;
        }
        Ok(())
    }

    pub fn is_off_screen(&self) -> bool {
        self.off_screen.get()
    }

    fn leave_scene(&self) -> Result<()> {
        self.pointer_left();
        self.visible.set(false);
        self.wheel_remainder.set(Vector2F::zero());
        self.button_down.set(false);
        if let Some(composition) = &self.composition {
            self._environment.pointer_owner.leave(composition);
            composition.visual.set_visible(false)?;
        }
        Ok(())
    }

    /// Asks WebView2 to suspend a hidden page's renderer to save CPU and memory. Resolves to whether
    /// the page is suspended; a shown page, one playing audio, or a runtime without the API is left
    /// running.
    pub async fn suspend(&self) -> Result<bool> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        if self.applied_visibility.get() != Some(false) || self.is_playing_audio() {
            return Ok(false);
        }
        let Ok(webview) = self.webview.cast::<ICoreWebView2_3>() else {
            return Ok(false);
        };
        let mut suspended = BOOL::default();
        unsafe { webview.IsSuspended(&mut suspended)? };
        if suspended.as_bool() {
            return Ok(true);
        }
        let (tx, rx) = oneshot::channel();
        let handler = TrySuspendCompletedHandler::create(Box::new(move |result, suspended| {
            let _ = tx.send(result.map(|()| suspended));
            Ok(())
        }));
        unsafe { webview.TrySuspend(&handler)? };
        let suspended = rx.await.context("browser suspend callback dropped")??;
        // The page may have been shown while the request was in flight.
        if !self.closed.get() && self.applied_visibility.get() == Some(true) {
            self.resume()?;
            return Ok(false);
        }
        Ok(suspended)
    }

    /// Resumes a suspended page; a running page or a runtime without the API is left as is.
    pub fn resume(&self) -> Result<()> {
        if self.closed.get() {
            return Ok(());
        }
        let Ok(webview) = self.webview.cast::<ICoreWebView2_3>() else {
            return Ok(());
        };
        let mut suspended = BOOL::default();
        unsafe { webview.IsSuspended(&mut suspended)? };
        if suspended.as_bool() {
            unsafe { webview.Resume()? };
        }
        Ok(())
    }

    /// Whether the document is playing audio. Unknown on older runtimes, reported as silent.
    pub fn is_playing_audio(&self) -> bool {
        if self.closed.get() {
            return false;
        }
        let Ok(webview) = self.webview.cast::<ICoreWebView2_8>() else {
            return false;
        };
        let mut playing = BOOL::default();
        unsafe { webview.IsDocumentPlayingAudio(&mut playing) }.is_ok() && playing.as_bool()
    }

    /// Silences the page's audio, or lets it play again. Lasts as long as the page.
    pub fn set_muted(&self, muted: bool) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let webview = self
            .webview
            .cast::<ICoreWebView2_8>()
            .context("this WebView2 runtime cannot mute pages")?;
        unsafe { webview.SetIsMuted(muted)? };
        Ok(())
    }

    /// The controller is shown but its content stays off screen until
    /// [`Self::reveal_after_first_frame`] sees a composed frame.
    pub fn awaits_first_frame(&self) -> bool {
        !self.closed.get()
            && self.applied_visibility.get() == Some(true)
            && !self.visible.get()
            && !self.off_screen.get()
    }

    /// Waits until the shown page has composed a frame, then puts it on screen. A page that does
    /// not report one within [`FIRST_FRAME_TIMEOUT`] is revealed anyway.
    pub async fn reveal_after_first_frame(&self) -> Result<()> {
        let waited = self
            .wait_for_animation_frames()
            .with_timeout(FIRST_FRAME_TIMEOUT)
            .await;
        // Rendering stops while hidden, so a page hidden mid-wait has not proven a frame.
        if waited.is_ok() || self.applied_visibility.get() == Some(true) {
            self.first_frame.set(true);
        }
        if self.awaits_first_frame() {
            self.reveal()?;
        }
        match waited {
            Ok(result) => result,
            Err(_) => {
                log::debug!("Browser page did not report a first frame in time");
                Ok(())
            }
        }
    }

    async fn wait_for_animation_frames(&self) -> Result<()> {
        // A navigation that replaces the document fails the pending evaluation.
        let mut last_error = None;
        for _ in 0..3 {
            anyhow::ensure!(!self.closed.get(), "browser page is closed");
            match self
                .devtools_command("Runtime.evaluate", FIRST_FRAME_PROBE)
                .await
            {
                Ok(_) => return Ok(()),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("browser first frame probe failed")))
    }

    fn reveal(&self) -> Result<()> {
        if let Some(composition) = &self.composition {
            composition.visual.set_visible(true)?;
        }
        self.visible.set(true);
        Ok(())
    }

    /// Fills blank pages and the frames WebView2 composes before a page paints (right after showing
    /// it, or while a document loads), which otherwise flash white over the host UI.
    pub fn set_background_color(&self, color: ColorU) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let color = opaque(color);
        if self.background.get() == Some(color) {
            return Ok(());
        }
        // In dark mode Chromium paints blank documents with its own canvas color instead of the
        // default background, so blank pages get the color as an author style.
        let script = blank_page_background_script(color);
        let new_documents = serde_json::json!({ "source": script }).to_string();
        self.send_devtools_command("Page.addScriptToEvaluateOnNewDocument", &new_documents)?;
        let current = serde_json::json!({ "expression": script }).to_string();
        self.send_devtools_command("Runtime.evaluate", &current)?;
        self.canvas.set_loading_color(color)?;
        self.background.set(Some(color));
        Ok(())
    }

    pub fn is_composed(&self) -> bool {
        self.composition.is_some()
    }

    /// Forwards spatial input in logical pixels relative to the page's content origin.
    pub fn send_mouse_input(
        &self,
        kind: COREWEBVIEW2_MOUSE_EVENT_KIND,
        keys: COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS,
        mouse_data: u32,
        position: Vector2F,
    ) -> Result<()> {
        anyhow::ensure!(self.visible.get(), "browser page is hidden");
        let composition = self
            .composition
            .as_ref()
            .context("spatial input requires a composed browser page")?;
        // Sibling traversal can deliver an old surface's Leave after a new surface's Move.
        if kind == COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE {
            if self._environment.pointer_owner.leave(composition).is_none() {
                return Ok(());
            }
        } else if kind == COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE
            && let Some(previous) = self._environment.pointer_owner.enter(composition)
        {
            unsafe {
                previous.controller.SendMouseInput(
                    COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                    0,
                    POINT::default(),
                )?
            };
        }
        let scale = self.scale();
        let point = POINT {
            x: (position.x() * scale).round() as i32,
            y: (position.y() * scale).round() as i32,
        };
        unsafe {
            composition
                .controller
                .SendMouseInput(kind, keys, mouse_data, point)?
        };
        Ok(())
    }

    pub fn focus(&self) -> Result<()> {
        anyhow::ensure!(self.visible.get(), "browser page is hidden");
        unsafe {
            self.controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)?
        };
        Ok(())
    }

    /// Returns keyboard input to the owning WarpUI window after a host interaction.
    pub fn focus_parent(&self) -> Result<()> {
        let parent = self
            .parent
            .as_any()
            .downcast_ref::<Window>()
            .context("browser requires a Windows window")?;
        let hwnd = parent.browser_parent()?;
        unsafe {
            // SetFocus returns the previous window, which can be null on a successful focus change.
            let _ = SetFocus(Some(hwnd));
            anyhow::ensure!(
                GetFocus() == hwnd,
                "browser parent did not receive keyboard focus"
            );
        }
        Ok(())
    }

    pub fn reload(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        unsafe { self.webview.Reload()? };
        Ok(())
    }

    pub fn go_back(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let mut available = BOOL::default();
        unsafe { self.webview.CanGoBack(&mut available)? };
        anyhow::ensure!(available.as_bool(), "browser has no previous history entry");
        unsafe { self.webview.GoBack()? };
        Ok(())
    }

    pub fn go_forward(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let mut available = BOOL::default();
        unsafe { self.webview.CanGoForward(&mut available)? };
        anyhow::ensure!(available.as_bool(), "browser has no next history entry");
        unsafe { self.webview.GoForward()? };
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        unsafe { self.webview.Stop()? };
        Ok(())
    }

    pub fn open_dev_tools(&self) -> Result<()> {
        unsafe { self.webview.OpenDevToolsWindow()? };
        Ok(())
    }

    pub fn browser_process_id(&self) -> Result<u32> {
        let mut id = 0;
        unsafe { self.webview.BrowserProcessId(&mut id)? };
        Ok(id)
    }

    /// Queries this page's native CDP identity, including when no debugging port is exposed.
    pub async fn devtools_target_id(&self) -> Result<String> {
        let response = self.devtools_command("Target.getTargetInfo", "{}").await?;
        parse_target_id(&response)
    }

    /// Sends a DevTools Protocol command without waiting for its result; failures are logged.
    pub fn send_devtools_command(&self, method: &str, params: &str) -> Result<()> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let name = method.to_owned();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
                if let Err(error) = result {
                    log::warn!("Browser DevTools command {name} failed: {error}");
                }
                Ok(())
            }));
        let method = HSTRING::from(method);
        let params = HSTRING::from(params);
        unsafe {
            self.webview.CallDevToolsProtocolMethod(
                PCWSTR(method.as_ptr()),
                PCWSTR(params.as_ptr()),
                &handler,
            )?
        };
        Ok(())
    }

    /// Evaluates `expression` with the DOM of the page but in a JavaScript world of its own, whose
    /// functions the page cannot replace. Waits for a promise it returns.
    pub async fn evaluate_isolated(&self, expression: &str) -> Result<String> {
        let tree: serde_json::Value =
            serde_json::from_str(&self.devtools_command("Page.getFrameTree", "{}").await?)?;
        let world = serde_json::json!({
            "frameId": tree["frameTree"]["frame"]["id"],
            "worldName": "kikito",
        });
        let world: serde_json::Value = serde_json::from_str(
            &self
                .devtools_command("Page.createIsolatedWorld", &world.to_string())
                .await?,
        )?;
        let context = world["executionContextId"]
            .as_i64()
            .context("the page did not create an isolated world")?;
        let params = serde_json::json!({
            "expression": expression,
            "contextId": context,
            "awaitPromise": true,
            "returnByValue": true,
        });
        self.devtools_command("Runtime.evaluate", &params.to_string())
            .await
    }

    /// Sends a DevTools Protocol command and waits for its answer.
    pub async fn devtools_command(&self, method: &str, params: &str) -> Result<String> {
        anyhow::ensure!(!self.closed.get(), "browser page is closed");
        let (tx, rx) = oneshot::channel();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, json| {
                let _ = tx.send(result.map(|()| json));
                Ok(())
            }));
        let name = HSTRING::from(method);
        let params = HSTRING::from(params);
        unsafe {
            self.webview.CallDevToolsProtocolMethod(
                PCWSTR(name.as_ptr()),
                PCWSTR(params.as_ptr()),
                &handler,
            )?
        };
        Ok(rx
            .await
            .with_context(|| format!("browser {method} callback dropped"))??)
    }
}

/// Where the window draws its pages, after changing its renderer to DX12 if it uses another one.
async fn composition_of(window: &Window) -> Result<Rc<BrowserComposition>> {
    let mut composition = window.browser_composition();
    if composition.is_err() && window.request_dx12_renderer() {
        let mut waited = Duration::ZERO;
        while composition.is_err() && waited < RENDERER_CHANGE_TIMEOUT {
            Timer::after(RENDERER_CHANGE_INTERVAL).await;
            waited += RENDERER_CHANGE_INTERVAL;
            composition = window.browser_composition();
        }
    }
    composition
}

fn parse_target_id(response: &str) -> Result<String> {
    let response: serde_json::Value =
        serde_json::from_str(response).context("invalid browser target response")?;
    let target = response
        .get("targetInfo")
        .and_then(|info| info.get("targetId"))
        .and_then(|id| id.as_str())
        .filter(|id| !id.is_empty())
        .context("browser target response has no target ID")?;
    Ok(target.to_owned())
}

impl Drop for BrowserPage {
    fn drop(&mut self) {
        // Close the controller before releasing the parent and shared environment.
        let _ = self.close();
    }
}

/// WebView2 rejects partially transparent backgrounds, and a transparent one would expose the hole
/// the host UI leaves for the page.
fn opaque(color: ColorU) -> ColorU {
    ColorU {
        a: u8::MAX,
        ..color
    }
}

/// Paints a top-level `about:blank` document with `color`, replacing a previously applied color.
fn blank_page_background_script(color: ColorU) -> String {
    let ColorU { r, g, b, .. } = color;
    format!(
        "(() => {{ if (window !== window.top || location.href !== 'about:blank') return; \
         const sheet = new CSSStyleSheet(); \
         sheet.replaceSync('html {{ background: #{r:02x}{g:02x}{b:02x}; }}'); \
         document.adoptedStyleSheets = [...document.adoptedStyleSheets \
         .filter(s => s !== window.__kikitoBlankBackground), sheet]; \
         window.__kikitoBlankBackground = sheet; }})()"
    )
}

fn webview_color(color: ColorU) -> COREWEBVIEW2_COLOR {
    COREWEBVIEW2_COLOR {
        A: color.a,
        R: color.r,
        G: color.g,
        B: color.b,
    }
}

fn physical_bounds(bounds: RectF, scale: f32) -> RECT {
    RECT {
        left: (bounds.origin().x() * scale).round() as i32,
        top: (bounds.origin().y() * scale).round() as i32,
        right: (bounds.lower_right().x() * scale).round() as i32,
        bottom: (bounds.lower_right().y() * scale).round() as i32,
    }
}

fn physical_viewport(bounds: RectF, visible: Option<RectF>, scale: f32) -> Result<(RECT, RectF)> {
    anyhow::ensure!(scale.is_finite() && scale > 0., "invalid browser scale");
    for rect in std::iter::once(bounds).chain(visible) {
        anyhow::ensure!(
            rect.width() >= 0. && rect.height() >= 0.,
            "invalid browser bounds"
        );
        for edge in [rect.origin_x(), rect.origin_y(), rect.max_x(), rect.max_y()] {
            let physical = f64::from(edge * scale);
            anyhow::ensure!(
                physical.is_finite()
                    && physical >= f64::from(i32::MIN)
                    && physical <= f64::from(i32::MAX),
                "browser bounds exceed physical coordinates"
            );
        }
    }
    let rect = physical_bounds(bounds, scale);
    anyhow::ensure!(
        i64::from(rect.right) - i64::from(rect.left) <= i64::from(i32::MAX)
            && i64::from(rect.bottom) - i64::from(rect.top) <= i64::from(i32::MAX),
        "browser viewport is too large"
    );
    let clip = visible
        .and_then(|visible| bounds.intersection(visible))
        .map(|visible| {
            let visible = physical_bounds(visible, scale);
            RectF::new(
                Vector2F::new(
                    (visible.left - rect.left) as f32,
                    (visible.top - rect.top) as f32,
                ),
                Vector2F::new(
                    (visible.right - visible.left) as f32,
                    (visible.bottom - visible.top) as f32,
                ),
            )
        })
        .unwrap_or_default();
    Ok((rect, clip))
}

#[cfg(test)]
#[path = "browser_tests.rs"]
mod tests;
