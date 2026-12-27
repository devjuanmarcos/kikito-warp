use std::rc::Rc;

use anyhow::Result;

use super::BrowserPage;
use crate::elements::Point;
use crate::event::DispatchedEvent;
use crate::geometry::rect::RectF;
use crate::geometry::vector::Vector2F;
use crate::{
    AfterLayoutContext, AppContext, Element, Event, EventContext, LayoutContext, PaintContext,
    SizeConstraint,
};

type PressHandler = Box<dyn Fn(&mut EventContext, &AppContext)>;

/// Routes pointer input through WarpUI hit testing to the page below the window's surface.
/// The child must occupy the same logical bounds as the native page.
/// Ancestors must dispatch pointer observations even when an overlay handles them (for example,
/// a broadcast Stack), so the page learns that it became covered.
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

    /// Makes the page interactive: hover, scrolling, presses, drags and releases. A press on the
    /// page moves keyboard focus into it; a press anywhere else returns focus to the host.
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

    fn return_keyboard(&self) {
        if self.page.keyboard_focus.get() {
            self.report(self.page.focus_parent());
        }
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
        if !self.buttons {
            self.return_keyboard();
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
            Event::MouseMoved { position, .. } => {
                // Without button input an agent owns the page; hover must not reach it either.
                let over = self.buttons && !handled && self.hit(*position, ctx);
                self.page.set_pointer_over(over);
            }
            // A control-click arrives as a right press, but the left button is what comes up.
            Event::LeftMouseDown { position, .. } | Event::RightMouseDown { position, .. } => {
                if self.buttons && !handled && self.hit(*position, ctx) {
                    self.page.keyboard_focus.set(true);
                    self.page.button_down.set(self.page.forward_event(true));
                    if let Some(on_press) = &self.on_press {
                        on_press(ctx, app);
                    }
                    return true;
                }
                self.return_keyboard();
            }
            Event::LeftMouseDragged { .. } if self.buttons && self.page.button_down.get() => {
                self.page.forward_event(false);
                return true;
            }
            Event::LeftMouseUp { .. } if self.page.button_down.replace(false) => {
                self.page.forward_event(false);
                return true;
            }
            Event::ScrollWheel { position, .. }
                if self.buttons && !handled && self.hit(*position, ctx) =>
            {
                self.page.forward_event(false);
                return true;
            }
            _ => {}
        }
        handled
    }
}
