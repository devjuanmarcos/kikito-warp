use super::*;

#[test]
fn native_viewport_clip_uses_snapped_global_edges_and_local_physical_coordinates() {
    let bounds = RectF::new(Vector2F::new(0.4, 64.4), Vector2F::new(100.4, 200.4));
    let visible = RectF::new(Vector2F::new(10.4, 80.4), Vector2F::new(40.4, 50.4));
    let (native, clip) = physical_viewport(bounds, Some(visible), 1.5).unwrap();
    assert_eq!(
        (native.left, native.top, native.right, native.bottom),
        (1, 97, 151, 397)
    );
    assert_eq!(
        clip,
        RectF::new(Vector2F::new(15., 24.), Vector2F::new(60., 75.))
    );
}

#[test]
fn native_viewport_clamps_clip_and_keeps_geometry_when_fully_clipped() {
    let bounds = RectF::new(Vector2F::new(0.4, 64.4), Vector2F::new(100.4, 200.4));
    let surrounding = RectF::new(Vector2F::new(-10., -20.), Vector2F::new(500., 500.));
    let (_, clip) = physical_viewport(bounds, Some(surrounding), 1.5).unwrap();
    assert_eq!(
        clip,
        RectF::new(Vector2F::zero(), Vector2F::new(150., 300.))
    );
    for visible in [
        None,
        Some(RectF::new(
            Vector2F::new(900., 900.),
            Vector2F::new(10., 10.),
        )),
    ] {
        let (native, clip) = physical_viewport(bounds, visible, 1.5).unwrap();
        assert_eq!(
            (native.left, native.top, native.right, native.bottom),
            (1, 97, 151, 397)
        );
        assert_eq!(clip, RectF::default());
    }
}

#[test]
fn native_viewport_rejects_nonfinite_negative_and_unrepresentable_geometry() {
    let valid = RectF::new(Vector2F::zero(), Vector2F::new(100., 100.));
    for scale in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(physical_viewport(valid, Some(valid), scale).is_err());
    }
    for invalid in [
        RectF::new(Vector2F::new(f32::NAN, 0.), Vector2F::new(100., 100.)),
        RectF::new(Vector2F::zero(), Vector2F::new(-1., 100.)),
    ] {
        assert!(physical_viewport(invalid, Some(valid), 1.).is_err());
        assert!(physical_viewport(valid, Some(invalid), 1.).is_err());
    }
    let huge = RectF::new(
        Vector2F::new(-2_000_000_000., 0.),
        Vector2F::new(4_000_000_000., 100.),
    );
    assert!(physical_viewport(huge, Some(valid), 1.).is_err());
    assert_eq!(physical_viewport(valid, Some(huge), 1.).unwrap().1, valid);
}

#[test]
fn target_identity_is_opaque_and_independent_of_document_url() {
    assert_eq!(
        parse_target_id(
            r#"{"targetInfo":{"targetId":"opaque:target-1","url":"https://same.example/"}}"#
        )
        .unwrap(),
        "opaque:target-1"
    );
    assert_eq!(
        parse_target_id(
            r#"{"targetInfo":{"targetId":"other-target","url":"https://same.example/"}}"#
        )
        .unwrap(),
        "other-target"
    );
}

#[test]
fn missing_or_malformed_target_identity_is_rejected() {
    for response in [
        "",
        "{",
        "null",
        "{}",
        r#"{"targetInfo":{}}"#,
        r#"{"targetInfo":{"targetId":""}}"#,
        r#"{"targetInfo":{"targetId":42}}"#,
    ] {
        assert!(parse_target_id(response).is_err(), "response: {response}");
    }
}

#[test]
fn physical_bounds_snap_edges_instead_of_rounding_width_independently() {
    let bounds = RectF::new(Vector2F::new(0.4, 64.4), Vector2F::new(100.4, 200.4));
    let rect = physical_bounds(bounds, 1.5);
    assert_eq!(
        (rect.left, rect.top, rect.right, rect.bottom),
        (1, 97, 151, 397)
    );
    assert_eq!(rect.right - rect.left, 150);
}

#[test]
fn adjacent_native_pages_share_the_same_physical_edge_at_fractional_scale() {
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        let left = physical_bounds(
            RectF::new(Vector2F::new(0., 64.), Vector2F::new(333.5, 600.)),
            scale,
        );
        let right = physical_bounds(
            RectF::new(Vector2F::new(333.5, 64.), Vector2F::new(333.5, 600.)),
            scale,
        );
        assert_eq!(left.right, right.left, "scale {scale}");
        assert_eq!(left.top, right.top);
        assert_eq!(left.bottom, right.bottom);
    }
}

#[test]
fn page_background_is_forced_opaque_and_keeps_its_channels() {
    let color = opaque(ColorU::new(0x12, 0x34, 0x56, 0x80));
    assert_eq!(color, ColorU::new(0x12, 0x34, 0x56, 0xff));
    let native = webview_color(color);
    assert_eq!(
        (native.A, native.R, native.G, native.B),
        (0xff, 0x12, 0x34, 0x56)
    );
}

#[test]
fn extension_folders_are_the_subfolders_with_a_manifest() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["b", "a", "no-manifest"] {
        std::fs::create_dir(dir.path().join(name)).unwrap();
    }
    std::fs::write(dir.path().join("a").join("manifest.json"), "{}").unwrap();
    std::fs::write(dir.path().join("b").join("manifest.json"), "{}").unwrap();
    std::fs::write(dir.path().join("manifest.json"), "{}").unwrap();

    assert_eq!(
        extension_folders(dir.path()),
        vec![dir.path().join("a"), dir.path().join("b")]
    );
    assert!(extension_folders(&dir.path().join("missing")).is_empty());
}
