use std::rc::Rc;

use super::{PointerOwner, is_double_click, wheel_delta};

#[test]
fn stale_leave_cannot_clear_the_new_pointer_owner() {
    for reverse in [false, true] {
        let left = Rc::new(0);
        let right = Rc::new(1);
        let (previous, next) = if reverse {
            (&right, &left)
        } else {
            (&left, &right)
        };
        let owner = PointerOwner::default();
        assert!(owner.enter(previous).is_none());
        assert!(Rc::ptr_eq(&owner.enter(next).unwrap(), previous));
        assert!(owner.leave(previous).is_none());
        assert!(owner.enter(next).is_none());
        assert!(Rc::ptr_eq(&owner.leave(next).unwrap(), next));
        assert!(owner.leave(next).is_none());
    }
}

#[test]
fn pointer_owner_does_not_retain_closed_pages() {
    let owner = PointerOwner::default();
    let page = Rc::new(0);
    let weak = Rc::downgrade(&page);
    assert!(owner.enter(&page).is_none());
    drop(page);
    assert!(weak.upgrade().is_none());
    assert!(owner.enter(&Rc::new(1)).is_none());
}

#[test]
fn wheel_units_preserve_direction_and_fractional_motion() {
    for (lines, expected) in [(1., 120), (-1., -120), (0.5, 60), (-0.5, -60), (0., 0)] {
        assert_eq!(wheel_delta(lines, 0.), (expected, 0.));
    }
    for sign in [1., -1.] {
        let mut remainder = 0.;
        let mut total = 0;
        for _ in 0..4 {
            let (ticks, next) = wheel_delta(sign / 480., remainder);
            total += ticks;
            remainder = next;
        }
        assert_eq!(total, sign as i32);
        assert_eq!(remainder, 0.);
    }
}

#[test]
fn invalid_wheel_motion_does_not_poison_future_input() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(wheel_delta(value, 0.25), (0, 0.));
        assert_eq!(wheel_delta(0., value), (0, 0.));
    }
}

#[test]
fn only_the_second_press_of_each_pair_is_a_double_click() {
    for (count, expected) in [(0, false), (1, false), (2, true), (3, false), (4, true)] {
        assert_eq!(is_double_click(count), expected);
    }
}
