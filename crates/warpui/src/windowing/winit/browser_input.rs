use std::cell::RefCell;
use std::rc::{Rc, Weak};

use anyhow::Result;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL, COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK,
    COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN, COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE, COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON, COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT,
};

use super::BrowserPage;
use crate::elements::Point;
use crate::event::DispatchedEvent;
use crate::geometry::rect::RectF;
use crate::geometry::vector::Vector2F;
use crate::{
    AfterLayoutContext, AppContext, Element, Event, EventContext, LayoutContext, PaintContext,
    SizeConstraint,
};

pub(super) struct PointerOwner<T> {
    owner: RefCell<Weak<T>>,
}

impl<T> Default for PointerOwner<T> {
    fn default() -> Self {
        Self {
            owner: RefCell::new(Weak::new()),
        }
    }
}

impl<T> PointerOwner<T> {
    pub(super) fn enter(&self, next: &Rc<T>) -> Option<Rc<T>> {
        let previous = self.owner.replace(Rc::downgrade(next)).upgrade();
        previous.filter(|previous| !Rc::ptr_eq(previous, next))
    }

    pub(super) fn leave(&self, current: &Rc<T>) -> Option<Rc<T>> {
        let mut owner = self.owner.borrow_mut();
        if owner.ptr_eq(&Rc::downgrade(current)) {
            std::mem::replace(&mut *owner, Weak::new()).upgrade()
        } else {
            None
        }
    }
}

type PressHandler = Box<dyn Fn(&mut EventContext, &AppContext)>;

/// Routes hover and line-wheel input through WarpUI hit testing to a composed browser page.
/// The child must occupy the same logical bounds as the native page. Left-button input is opt-in;
/// other buttons and pixel-precise scrolling require separate handling.
/// Ancestors must dispatch pointer observations even when an overlay handles them (for example,
/// a broadcast Stack), so the page can receive Leave when it becomes covered.
pub struct BrowserInputSurface {
    page: Rc<BrowserPage>,
    child: Box<dyn Element>,
    origin: Option<Point>,
    on_error: Box<dyn Fn(anyhow::Error)>,
    buttons: bool,
    on_press: Option<PressHandler>,
}

impl BrowserInputSurface {
    pub fn new(
        page: Rc<BrowserPage>,
        child: Box<dyn Element>,
        on_error: impl Fn(anyhow::Error) + 'static,
    ) -> Self {
        Self {
            page,
            child,
            origin: None,
            on_error: Box::new(on_error),
            buttons: false,
            on_press: None,
        }
    }

    /// Runs after a press was forwarded to the page, so the host can mark its pane as active.
    pub fn on_press(mut self, callback: impl Fn(&mut EventContext, &AppContext) + 'static) -> Self {
        self.on_press = Some(Box::new(callback));
        self
    }

    /// Makes the page interactive: hover, wheel and left-button presses, drags and releases. A press
    /// on the page moves keyboard focus into it; a press anywhere else returns focus to the host.
    pub fn with_button_input(mut self) -> Self {
        self.buttons = true;
        self
    }

    fn report(&self, result: Result<()>) {
        if let Err(error) = result {
            (self.on_error)(error);
        }
    }

    fn hit(&self, position: Vector2F, ctx: &EventContext) -> bool {
        self.page.visible.get()
            && self.origin.zip(self.size()).is_some_and(|(origin, size)| {
                !ctx.is_covered(Point::from_vec2f(position, origin.z_index()))
                    && ctx
                        .visible_rect(origin, size)
                        .is_some_and(|rect| rect.contains_point(position))
            })
    }
}

impl Element for BrowserInputSurface {
    fn layout(
        &mut self,
        constraint: SizeConstraint,
        ctx: &mut LayoutContext,
        app: &AppContext,
    ) -> Vector2F {
        self.child.layout(constraint, ctx, app)
    }

    fn after_layout(&mut self, ctx: &mut AfterLayoutContext, app: &AppContext) {
        self.child.after_layout(ctx, app);
    }

    fn paint(&mut self, origin: Vector2F, ctx: &mut PaintContext, app: &AppContext) {
        // Losing button input (an agent took the page) must also take the keyboard back.
        if !self.buttons && self.page.keyboard_focus.replace(false) {
            self.report(self.page.focus_parent());
        }
        if self.page.visible.get() {
            let bounds = RectF::new(
                origin,
                self.child
                    .size()
                    .expect("browser surface must be laid out before painting"),
            );
            let visible = ctx.scene.visible_rect(
                Point::from_vec2f(origin, ctx.scene.z_index()),
                bounds.size(),
            );
            self.page.set_layout_scale(ctx.scene.scale_factor());
            if let Err(error) = self.page.set_viewport(bounds, visible) {
                self.report(Err(error));
                self.report(self.page.set_visible(false));
                self.origin = None;
                return;
            }
            ctx.scene.start_native_surface_layer(bounds);
            self.child.paint(origin, ctx, app);
            self.origin = Some(Point::from_vec2f(origin, ctx.scene.max_active_z_index()));
            ctx.scene.stop_layer();
            return;
        }
        self.child.paint(origin, ctx, app);
        self.origin = Some(Point::from_vec2f(origin, ctx.scene.max_active_z_index()));
    }

    fn size(&self) -> Option<Vector2F> {
        self.child.size()
    }

    fn origin(&self) -> Option<Point> {
        self.origin
    }

    fn dispatch_event(
        &mut self,
        event: &DispatchedEvent,
        ctx: &mut EventContext,
        app: &AppContext,
    ) -> bool {
        let handled = self.child.dispatch_event(event, ctx, app);
        match event.raw_event() {
            Event::MouseMoved {
                position,
                is_synthetic,
                ..
            } => {
                // Without button input an agent owns the page; hover must not reach it either.
                if self.buttons && !handled && self.hit(*position, ctx) {
                    if !is_synthetic {
                        self.report(self.page.send_mouse_input(
                            COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                            COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                            0,
                            *position - self.origin.unwrap().xy(),
                        ));
                    }
                    self.page.pointer_entered();
                } else if self.page.visible.get() {
                    self.page.pointer_left();
                    self.report(self.page.send_mouse_input(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                        0,
                        Vector2F::zero(),
                    ));
                }
            }
            Event::LeftMouseDown {
                position,
                modifiers,
                click_count,
                ..
            } => {
                if self.buttons && !handled && self.hit(*position, ctx) {
                    let local = *position - self.origin.unwrap().xy();
                    let kind = if is_double_click(*click_count) {
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK
                    } else {
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN
                    };
                    let mut keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON.0;
                    if modifiers.ctrl {
                        keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL.0;
                    }
                    if modifiers.shift {
                        keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT.0;
                    }
                    match self.page.focus() {
                        Ok(()) => {
                            self.page.keyboard_focus.set(true);
                            let pressed = self
                                .page
                                .send_mouse_input(
                                    COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                                    COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                                    0,
                                    local,
                                )
                                .and_then(|()| {
                                    self.page.send_mouse_input(
                                        kind,
                                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys),
                                        0,
                                        local,
                                    )
                                });
                            match pressed {
                                Ok(()) => self.page.button_down.set(true),
                                Err(error) => self.report(Err(error)),
                            }
                        }
                        Err(error) => self.report(Err(error)),
                    }
                    if let Some(on_press) = &self.on_press {
                        on_press(ctx, app);
                    }
                    return true;
                }
                if self.page.keyboard_focus.replace(false) {
                    self.report(self.page.focus_parent());
                }
            }
            Event::LeftMouseDragged { position, .. }
                if self.buttons && self.page.button_down.get() =>
            {
                if let Some(origin) = self.origin {
                    self.report(self.page.send_mouse_input(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_LEFT_BUTTON,
                        0,
                        *position - origin.xy(),
                    ));
                }
                return true;
            }
            Event::LeftMouseUp { position, .. } if self.page.button_down.get() => {
                self.page.button_down.set(false);
                if let Some(origin) = self.origin {
                    self.report(self.page.send_mouse_input(
                        COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
                        COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE,
                        0,
                        *position - origin.xy(),
                    ));
                }
                return true;
            }
            Event::ScrollWheel {
                position,
                delta,
                precise: false,
                modifiers,
            } if self.buttons && !handled && self.hit(*position, ctx) => {
                let local = *position - self.origin.unwrap().xy();
                let mut keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_NONE.0;
                if modifiers.ctrl {
                    keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_CONTROL.0;
                }
                if modifiers.shift {
                    keys |= COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS_SHIFT.0;
                }
                let keys = COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(keys);
                let remainder = self.page.wheel_remainder.get();
                // Winit reverses WM_MOUSEHWHEEL; WebView2 expects the original Windows direction.
                let (horizontal, x) = wheel_delta(-delta.x(), remainder.x());
                let (vertical, y) = wheel_delta(delta.y(), remainder.y());
                self.page.wheel_remainder.set(Vector2F::new(x, y));
                for (kind, ticks) in [
                    (COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL, horizontal),
                    (COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL, vertical),
                ] {
                    if ticks != 0 {
                        self.report(self.page.send_mouse_input(kind, keys, ticks as u32, local));
                    }
                }
                return true;
            }
            _ => {}
        }
        handled
    }
}

/// Win32 reports the second press of each pair as a double click.
fn is_double_click(click_count: u32) -> bool {
    click_count >= 2 && click_count.is_multiple_of(2)
}

fn wheel_delta(lines: f32, remainder: f32) -> (i32, f32) {
    let ticks = lines * 120. + remainder;
    if !ticks.is_finite() {
        return (0, 0.);
    }
    let whole = ticks as i32;
    (whole, ticks.fract())
}

#[cfg(test)]
#[path = "browser_input_tests.rs"]
mod tests;
