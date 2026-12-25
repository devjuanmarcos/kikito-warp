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
