use super::*;

fn switch() -> Switch {
    Switch::new(
        SwitchStateHandle::default(),
        UiComponentStyles::default(),
        None,
        None,
        None,
    )
}

#[test]
fn default_geometry_keeps_thumb_filling_a_double_width_track() {
    let off = switch().geometry(None);
    assert_eq!(off.track_width, 36.);
    assert_eq!(off.track_height, 18.);
    assert_eq!(off.thumb_size, 18.);
    assert_eq!(off.thumb_origin, vec2f(0., 0.));

    let on = switch().check(true).geometry(Some(12.));
    assert_eq!(on.track_width, 24.);
    assert_eq!(on.thumb_size, 12.);
    assert_eq!(on.thumb_origin, vec2f(12., 0.));
}

#[test]
fn custom_track_insets_the_thumb_on_both_states() {
    let off = switch().with_track(32., 18., 2.).geometry(Some(40.));
    assert_eq!(off.track_width, 32.);
    assert_eq!(off.track_height, 18.);
    assert_eq!(off.thumb_size, 14.);
    assert_eq!(off.thumb_origin, vec2f(2., 2.));

    let on = switch().with_track(32., 18., 2.).check(true).geometry(None);
    assert_eq!(on.thumb_size, 14.);
    assert_eq!(on.thumb_origin, vec2f(16., 2.));
}

#[test]
fn thumb_colors_follow_checked_state_and_yield_to_disabled_styles() {
    let off_fill = Fill::Solid(ColorU::new(1, 2, 3, 255));
    let on_fill = Fill::Solid(ColorU::new(4, 5, 6, 255));
    let disabled_fill = Fill::Solid(ColorU::new(7, 8, 9, 255));
    let disabled_styles = UiComponentStyles {
        foreground: Some(disabled_fill),
        ..Default::default()
    };

    let themed = switch().with_thumb_colors(off_fill, on_fill);
    assert_eq!(themed.thumb_color(UiComponentStyles::default()), off_fill);
    assert_eq!(themed.thumb_color(disabled_styles), off_fill);

    let checked = switch().with_thumb_colors(off_fill, on_fill).check(true);
    assert_eq!(checked.thumb_color(UiComponentStyles::default()), on_fill);

    let disabled = switch().with_thumb_colors(off_fill, on_fill).disable();
    assert_eq!(disabled.thumb_color(disabled_styles), disabled_fill);
    assert_eq!(disabled.thumb_color(UiComponentStyles::default()), off_fill);
}
