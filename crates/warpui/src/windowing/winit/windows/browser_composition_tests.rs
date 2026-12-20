use super::*;

#[test]
fn page_painted_into_presented_scene_stays() {
    let mut frames = FrameClock::default();
    let painted = frames.current();
    frames.install();
    let presented = frames.take_presented().unwrap();
    assert!(!left_presented_scene(painted, presented));
}

#[test]
fn page_left_out_of_a_scene_is_removed_only_once_that_scene_is_presented() {
    let mut frames = FrameClock::default();
    let painted = frames.current();
    frames.install();
    assert_eq!(frames.take_presented(), Some(0));

    frames.install();
    let presented = frames.take_presented().unwrap();
    assert!(left_presented_scene(painted, presented));
    assert_eq!(frames.take_presented(), None);
}

#[test]
fn presenting_settles_against_the_newest_installed_scene() {
    let mut frames = FrameClock::default();
    frames.install();
    let painted = frames.current();
    frames.install();
    assert_eq!(frames.take_presented(), Some(1));
    assert!(!left_presented_scene(painted, 1));
}

#[test]
fn page_painted_for_an_uninstalled_scene_is_kept() {
    let mut frames = FrameClock::default();
    frames.install();
    let painted = frames.current();
    let presented = frames.take_presented().unwrap();
    assert!(!left_presented_scene(painted, presented));
}
