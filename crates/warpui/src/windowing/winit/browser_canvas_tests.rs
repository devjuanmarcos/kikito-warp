use super::*;

#[test]
fn loaded_documents_get_a_white_canvas() {
    let theme = ColorU::new(3, 3, 3, 255);
    assert_eq!(canvas_color(Some(theme), false), Some(theme));
    assert_eq!(canvas_color(Some(theme), true), Some(ColorU::white()));
    assert_eq!(canvas_color(None, true), None);
}
