use super::*;

#[test]
fn only_tabs_of_another_terminal_are_off_limits() {
    let mine = "6f1c2c1e-6d4b-4f0b-9b52-3a7e2f0f9a10";
    let compact = "6F1C2C1E6D4B4F0B9B523A7E2F0F9A10";
    let other = "11111111-6d4b-4f0b-9b52-3a7e2f0f9a10";
    assert!(!belongs_to_another(None, Some(mine)));
    assert!(!belongs_to_another(None, None));
    assert!(!belongs_to_another(Some(mine), Some(compact)));
    assert!(belongs_to_another(Some(other), Some(mine)));
    assert!(belongs_to_another(Some(other), None));
}
