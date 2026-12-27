use super::*;

fn rect(x: f32, y: f32, width: f32, height: f32) -> RectF {
    RectF::new(Vector2F::new(x, y), Vector2F::new(width, height))
}

#[test]
fn expressions_may_end_like_statements() {
    let body = function_body("// waits\nnew Promise(resolve => resolve(1));\n");
    assert!(
        body.starts_with(
            "const value = await (\n// waits\nnew Promise(resolve => resolve(1))\n);\n"
        )
    );
}

#[test]
fn evaluations_answer_like_the_devtools_protocol() {
    let answer: Value = serde_json::from_str(&evaluation_answer(json!([1, "a"]))).unwrap();
    assert_eq!(answer["result"]["value"], json!([1, "a"]));
}

#[test]
fn page_points_follow_the_zoom_of_the_app_and_not_the_density_of_the_screen() {
    let bounds = rect(10., 20., 100., 50.);
    let (page, visible) = points(bounds, Some(bounds), 2., 2.).unwrap();
    assert_eq!(page, bounds);
    assert_eq!(visible, bounds);
    let (page, _) = points(bounds, Some(bounds), 3., 2.).unwrap();
    assert_eq!(page, rect(15., 30., 150., 75.));
}

#[test]
fn only_the_part_inside_the_page_is_shown() {
    let bounds = rect(10., 10., 100., 100.);
    let (page, visible) = points(bounds, Some(rect(0., 50., 60., 100.)), 1., 1.).unwrap();
    assert_eq!(page, bounds);
    assert_eq!(visible, rect(10., 50., 50., 60.));
    let (_, hidden) = points(bounds, None, 1., 1.).unwrap();
    assert_eq!(hidden.size(), Vector2F::zero());
}

#[test]
fn invalid_geometry_is_refused() {
    let bounds = rect(0., 0., 10., 10.);
    assert!(points(bounds, None, 0., 1.).is_err());
    assert!(points(rect(f32::NAN, 0., 10., 10.), None, 1., 1.).is_err());
    assert!(points(rect(0., 0., -1., 10.), None, 1., 1.).is_err());
}

#[test]
fn observers_that_went_away_are_forgotten() {
    let events = PageEvents::default();
    let (mailbox, _wake) = Mailbox::new(false);
    let mailbox = Rc::new(RefCell::new(mailbox));
    events.observers.borrow_mut().push(Rc::downgrade(&mailbox));
    events.each(|mailbox| mailbox.state.close_requested = true);
    assert!(mailbox.borrow().state.close_requested);
    drop(mailbox);
    events.each(|_| panic!("the observer is gone"));
    assert!(events.observers.borrow().is_empty());
}
