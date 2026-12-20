use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::platform::WindowStyle;

struct Leaf {
    render_count: Rc<Cell<usize>>,
}

impl Entity for Leaf {
    type Event = ();
}

impl View for Leaf {
    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        self.render_count.set(self.render_count.get() + 1);
        Empty::new().finish()
    }

    fn ui_name() -> &'static str {
        "Leaf"
    }
}

struct Root {
    leaf: ViewHandle<Leaf>,
    show_leaf: bool,
}

impl Entity for Root {
    type Event = ();
}

impl View for Root {
    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        if self.show_leaf {
            ChildView::new(&self.leaf).finish()
        } else {
            Empty::new().finish()
        }
    }

    fn ui_name() -> &'static str {
        "Root"
    }
}

impl TypedActionView for Root {
    type Action = ();
}

fn set_show_leaf(root: &ViewHandle<Root>, show_leaf: bool, app: &mut App) {
    root.update(app, |root, ctx| {
        root.show_leaf = show_leaf;
        ctx.notify();
    });
}

#[test]
fn notify_when_painted_defers_render_until_the_view_is_painted() {
    App::test((), |mut app| async move {
        let render_count = Rc::new(Cell::new(0));
        let (window_id, root) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            let render_count = render_count.clone();
            let leaf = ctx.add_view(|_| Leaf { render_count });
            Root {
                leaf,
                show_leaf: true,
            }
        });
        let leaf = root.read(&app, |root, _| root.leaf.clone());

        root.update(&mut app, |_, _| {});
        assert!(app.read(|ctx| ctx.was_view_painted_in_last_frame(window_id, leaf.id())));
        let renders_while_visible = render_count.get();

        set_show_leaf(&root, false, &mut app);
        assert!(!app.read(|ctx| ctx.was_view_painted_in_last_frame(window_id, leaf.id())));

        leaf.update(&mut app, |_, ctx| {
            assert!(!ctx.was_painted_in_last_frame());
            ctx.notify_when_painted();
        });
        root.update(&mut app, |_, ctx| ctx.notify());
        assert_eq!(render_count.get(), renders_while_visible);

        set_show_leaf(&root, true, &mut app);
        assert_eq!(render_count.get(), renders_while_visible + 1);
        assert!(app.read(|ctx| ctx.was_view_painted_in_last_frame(window_id, leaf.id())));

        // The deferred notification is consumed once the view has been painted.
        root.update(&mut app, |_, ctx| ctx.notify());
        assert_eq!(render_count.get(), renders_while_visible + 1);
    });
}

#[test]
fn notify_when_painted_renders_on_next_frame_when_already_visible() {
    App::test((), |mut app| async move {
        let render_count = Rc::new(Cell::new(0));
        let (_, root) = app.add_window(WindowStyle::NotStealFocus, |ctx| {
            let render_count = render_count.clone();
            let leaf = ctx.add_view(|_| Leaf { render_count });
            Root {
                leaf,
                show_leaf: true,
            }
        });
        let leaf = root.read(&app, |root, _| root.leaf.clone());
        root.update(&mut app, |_, _| {});
        let renders_while_visible = render_count.get();

        leaf.update(&mut app, |_, ctx| ctx.notify_when_painted());
        root.update(&mut app, |_, ctx| ctx.notify());
        assert_eq!(render_count.get(), renders_while_visible + 1);
    });
}
