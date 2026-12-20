use super::*;

#[test]
fn colors_parse_from_hex() {
    assert_eq!(rgb(0x5FCB8E), ColorU::new(0x5F, 0xCB, 0x8E, 255));
    assert_eq!(parse_color(Some("#F0C062")), rgb(0xF0C062));
    assert_eq!(parse_color(Some("nope")), rgb(0x8A8A94));
    assert_eq!(parse_color(None), rgb(0x8A8A94));
}

#[test]
fn text_ids_are_stable_and_distinct() {
    assert_eq!(text_id("pedidos/criar"), text_id("pedidos/criar"));
    assert_ne!(text_id("pedidos/criar"), text_id("pedidos/listar"));
}

#[test]
fn method_colors_follow_the_design() {
    assert_eq!(method_color(HttpMethod::Get), rgb(0x5FCB8E));
    assert_eq!(method_color(HttpMethod::Post), rgb(0xF0C062));
    assert_eq!(
        method_color(HttpMethod::Patch),
        method_color(HttpMethod::Put)
    );
    assert_eq!(status_colors(204).0, rgb(0x5FCB8E));
    assert_eq!(status_colors(409).0, rgb(0xFF8A7A));
}
