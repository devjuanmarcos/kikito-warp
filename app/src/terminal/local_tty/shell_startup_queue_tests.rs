use super::*;

use StartupDecision::{Start, Wait};

#[test]
fn painted_terminal_starts() {
    assert_eq!(startup_decision(false, true, true, Duration::ZERO), Start);
}

#[test]
fn unpainted_terminal_in_painted_window_waits_indefinitely() {
    assert_eq!(startup_decision(false, true, false, Duration::ZERO), Wait);
    assert_eq!(
        startup_decision(false, true, false, FIRST_FRAME_GRACE_PERIOD * 100),
        Wait
    );
}

#[test]
fn terminal_waits_for_the_first_frame_until_the_grace_period_expires() {
    assert_eq!(startup_decision(false, false, true, Duration::ZERO), Wait);
    assert_eq!(
        startup_decision(false, false, false, FIRST_FRAME_GRACE_PERIOD),
        Start
    );
}

#[test]
fn background_terminal_starts_without_being_painted() {
    assert_eq!(startup_decision(true, true, false, Duration::ZERO), Start);
    assert_eq!(startup_decision(true, false, false, Duration::ZERO), Start);
}
