use super::*;

#[test]
fn follows_the_conversation_only_from_its_end() {
    assert!(shows_end(900., f32::INFINITY, 900.));
    assert!(shows_end(870., f32::INFINITY, 900.));
    assert!(!shows_end(400., f32::INFINITY, 900.));
}

#[test]
fn keeps_following_when_the_content_or_the_screen_changes_size() {
    let opened_steps = shows_end(900., 900., 1500.);
    let closed_dialog = shows_end(700., 900., 700.);
    assert!(opened_steps && closed_dialog);
}

#[test]
fn a_mode_some_presses_away_is_reached_without_pressing_twice_in_one_mode() {
    let mut change = ModeChange::new(PermissionMode::Plan, PermissionMode::Ask);
    let steps = [
        Some(PermissionMode::Ask),
        Some(PermissionMode::AcceptEdits),
        Some(PermissionMode::AcceptEdits),
        None,
        Some(PermissionMode::Plan),
    ]
    .map(|mode| change.step(mode));
    assert_eq!(
        steps,
        [
            ModeStep::Wait,
            ModeStep::Press,
            ModeStep::Wait,
            ModeStep::Wait,
            ModeStep::Reached,
        ]
    );
}

#[test]
fn a_mode_that_the_session_does_not_offer_stops_after_one_lap() {
    let mut change = ModeChange::new(PermissionMode::Bypass, PermissionMode::Ask);
    assert_eq!(
        change.step(Some(PermissionMode::AcceptEdits)),
        ModeStep::Press
    );
    assert_eq!(change.step(Some(PermissionMode::Plan)), ModeStep::Press);
    assert_eq!(change.step(Some(PermissionMode::Ask)), ModeStep::Failed);
}

#[test]
fn a_mode_that_never_changes_is_given_up() {
    let mut change = ModeChange::new(PermissionMode::Plan, PermissionMode::Ask);
    let last = (0..MODE_READS)
        .map(|_| change.step(Some(PermissionMode::Ask)))
        .last();
    assert_eq!(last, Some(ModeStep::Failed));
}
