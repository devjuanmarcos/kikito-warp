use super::shown_first;

#[test]
fn shown_pages_come_before_hidden_ones() {
    let ordered = shown_first(vec![(1, false), (2, true), (3, false)]);
    assert_eq!(ordered, vec![(2, true), (1, false), (3, false)]);
}

#[test]
fn hidden_pages_keep_their_relative_order() {
    let ordered = shown_first(vec![(1, false), (2, false), (3, true), (4, false)]);
    assert_eq!(ordered, vec![(3, true), (1, false), (2, false), (4, false)]);
}
