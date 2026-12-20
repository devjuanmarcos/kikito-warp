use super::*;

#[test]
fn fractional_scissors_round_edges_without_exceeding_the_target() {
    let bounds = RectF::new(Vector2F::new(1.6, 2.6), Vector2F::new(8.4, 7.4));
    assert_eq!(scissor_rect(bounds), Some((2, 3, 8, 7)));
    let bounds = RectF::new(Vector2F::new(1.4, 2.4), Vector2F::new(0.2, 0.2));
    assert_eq!(scissor_rect(bounds), Some((1, 2, 1, 1)));
}

#[test]
fn empty_or_subpixel_scissors_skip_drawing_instead_of_reusing_the_previous_clip() {
    for size in [
        Vector2F::zero(),
        Vector2F::new(0.1, 10.),
        Vector2F::new(10., 0.1),
    ] {
        assert_eq!(scissor_rect(RectF::new(Vector2F::new(2., 2.), size)), None);
    }
}
