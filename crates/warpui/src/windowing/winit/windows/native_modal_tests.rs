use super::response_index;

#[test]
fn native_dialog_preserves_button_choice_and_treats_dismissal_as_cancel() {
    assert_eq!(response_index(100, 3), 0);
    assert_eq!(response_index(101, 3), 1);
    assert_eq!(response_index(102, 3), 2);
    for button_id in [0, 1, 2, -1, i32::MIN, 103, i32::MAX] {
        assert_eq!(response_index(button_id, 3), 2, "{button_id}");
    }
}
