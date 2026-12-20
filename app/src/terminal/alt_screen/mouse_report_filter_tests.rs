use super::*;
use crate::terminal::model::mouse::MouseAction;

const DRAG_ONLY: MouseTrackingModes = MouseTrackingModes {
    drag: true,
    any_motion: false,
};
const ANY_MOTION: MouseTrackingModes = MouseTrackingModes {
    drag: false,
    any_motion: true,
};
const CLICKS_ONLY: MouseTrackingModes = MouseTrackingModes {
    drag: false,
    any_motion: false,
};

fn event(button: MouseButton, action: MouseAction, row: usize, col: usize) -> MouseState {
    MouseState::new(button, action, Default::default()).set_point(Point { row, col })
}

fn drag(row: usize, col: usize) -> MouseState {
    event(MouseButton::LeftDrag, MouseAction::Pressed, row, col)
}

fn hover(row: usize, col: usize) -> MouseState {
    event(MouseButton::Move, MouseAction::Pressed, row, col)
}

#[test]
fn drag_within_the_same_cell_is_reported_once() {
    let mut filter = MouseReportFilter::default();

    assert!(filter.should_report(&drag(3, 4), DRAG_ONLY));
    assert!(!filter.should_report(&drag(3, 4), DRAG_ONLY));
    assert!(!filter.should_report(&drag(3, 4), DRAG_ONLY));
    assert!(filter.should_report(&drag(3, 5), DRAG_ONLY));
    assert!(filter.should_report(&drag(3, 4), DRAG_ONLY));
}

#[test]
fn drag_is_not_reported_without_motion_tracking() {
    let mut filter = MouseReportFilter::default();

    assert!(!filter.should_report(&drag(1, 1), CLICKS_ONLY));
    assert!(!filter.should_report(&drag(1, 2), CLICKS_ONLY));
}

#[test]
fn drag_is_reported_with_any_motion_tracking() {
    let mut filter = MouseReportFilter::default();

    assert!(filter.should_report(&drag(1, 1), ANY_MOTION));
}

#[test]
fn hover_requires_any_motion_tracking() {
    let mut filter = MouseReportFilter::default();

    assert!(!filter.should_report(&hover(2, 2), DRAG_ONLY));
    assert!(!filter.should_report(&hover(2, 2), CLICKS_ONLY));
    assert!(filter.should_report(&hover(2, 2), ANY_MOTION));
    assert!(!filter.should_report(&hover(2, 2), ANY_MOTION));
    assert!(filter.should_report(&hover(2, 3), ANY_MOTION));
}

#[test]
fn clicks_are_always_reported_and_reset_motion_deduplication() {
    let mut filter = MouseReportFilter::default();

    assert!(filter.should_report(
        &event(MouseButton::Left, MouseAction::Pressed, 5, 5),
        CLICKS_ONLY
    ));
    assert!(filter.should_report(&drag(5, 6), DRAG_ONLY));
    assert!(filter.should_report(
        &event(MouseButton::Left, MouseAction::Released, 5, 6),
        DRAG_ONLY
    ));
    assert!(filter.should_report(
        &event(MouseButton::Left, MouseAction::Pressed, 5, 6),
        DRAG_ONLY
    ));
    // The press resets deduplication, so a drag starting on the same cell is still reported.
    assert!(filter.should_report(&drag(5, 6), DRAG_ONLY));
}

#[test]
fn motion_without_a_point_is_not_deduplicated() {
    let mut filter = MouseReportFilter::default();
    let without_point = MouseState::new(
        MouseButton::LeftDrag,
        MouseAction::Pressed,
        Default::default(),
    );

    assert!(filter.should_report(&without_point, DRAG_ONLY));
    assert!(filter.should_report(&without_point, DRAG_ONLY));
}
