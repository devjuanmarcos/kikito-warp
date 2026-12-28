use super::*;

#[test]
fn tabs_scroll_only_when_they_no_longer_fit() {
    let strip_width = tab_strip_width(1076. + WINDOW_CONTROLS_INSET, 7);
    assert!(!tabs_overflow(0, strip_width));
    assert!(!tabs_overflow(6, strip_width));
    assert!(tabs_overflow(8, strip_width));
    assert!(tabs_overflow(
        1,
        tab_strip_width(162. + WINDOW_CONTROLS_INSET, 7)
    ));
}

#[test]
fn the_active_tab_is_revealed_once_per_change() {
    let mut scroll = TabStripScroll::default();
    assert_eq!(scroll.tab_to_reveal(Some(1), (9, 500)), Some(1));
    assert_eq!(scroll.tab_to_reveal(Some(1), (9, 500)), None);
    assert_eq!(scroll.tab_to_reveal(Some(1), (9, 400)), Some(1));
    assert_eq!(scroll.tab_to_reveal(Some(2), (9, 400)), Some(2));
    assert_eq!(scroll.tab_to_reveal(None, (9, 400)), None);
}
