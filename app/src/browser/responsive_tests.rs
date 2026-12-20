use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::vec2f;

use super::*;

fn stage(width: f32, height: f32) -> RectF {
    RectF::new(vec2f(100., 50.), vec2f(width, height))
}

#[test]
fn breakpoints_follow_the_ruler_ranges() {
    assert_eq!(Breakpoint::for_width(0), Breakpoint::Mobile);
    assert_eq!(Breakpoint::for_width(639), Breakpoint::Mobile);
    assert_eq!(Breakpoint::for_width(640), Breakpoint::Tablet);
    assert_eq!(Breakpoint::for_width(1023), Breakpoint::Tablet);
    assert_eq!(Breakpoint::for_width(1024), Breakpoint::Desktop);
    assert_eq!(Breakpoint::for_width(3840), Breakpoint::Desktop);
}

#[test]
fn presets_set_size_and_density() {
    let mut state = ResponsiveState::default();
    state.apply_preset(Some(3));
    assert_eq!(state.preset_label(), "iPad");
    assert_eq!((state.width, state.height, state.dpr), (768, 1024, 2));
    assert_eq!(state.breakpoint(), Breakpoint::Tablet);

    state.apply_preset(None);
    assert_eq!(state.preset_label(), "Responsivo");
    assert_eq!((state.width, state.height), (768, 1024));
}

#[test]
fn unknown_preset_index_falls_back_to_free_size() {
    let mut state = ResponsiveState::default();
    state.apply_preset(Some(PRESETS.len()));
    assert_eq!(state.preset, None);
    assert_eq!((state.width, state.height), (390, 844));
}

#[test]
fn rotation_swaps_sides_and_keeps_the_device() {
    let mut state = ResponsiveState::default();
    state.apply_preset(Some(0));
    state.rotate();
    assert_eq!((state.width, state.height), (667, 375));
    assert_eq!(state.preset, Some(0));
    assert!(!state.is_mobile());
    state.rotate();
    assert_eq!((state.width, state.height), (375, 667));
    assert!(state.is_mobile());
}

#[test]
fn a_custom_width_leaves_the_device_preset() {
    let mut state = ResponsiveState::default();
    state.apply_preset(Some(1));
    state.set_width(1024);
    assert_eq!(state.preset, None);
    assert_eq!((state.width, state.height), (1024, 844));
}

#[test]
fn sizes_are_clamped() {
    let mut state = ResponsiveState::default();
    state.set_size(10, 99_999);
    assert_eq!((state.width, state.height), (MIN_VIEWPORT, MAX_VIEWPORT));
}

#[test]
fn only_supported_densities_are_accepted() {
    let mut state = ResponsiveState::default();
    state.set_dpr(3);
    assert_eq!(state.dpr, 3);
    state.set_dpr(4);
    assert_eq!(state.dpr, 3);
}

#[test]
fn small_viewports_are_shown_at_full_size() {
    let state = ResponsiveState::default();
    assert_eq!(state.fit_scale(stage(1200., 900.)), 1.);
}

#[test]
fn large_viewports_scale_down_to_the_tighter_side() {
    let mut state = ResponsiveState::default();
    state.set_size(1440, 900);
    // Width: (752 - 32) / 1440 = 0.5; height: (632 - 32) / 900 = 0.666…
    assert!((state.fit_scale(stage(752., 632.)) - 0.5).abs() < 1e-6);
}

#[test]
fn fitted_rect_is_centered_in_the_stage() {
    let mut state = ResponsiveState::default();
    state.set_size(1440, 900);
    let stage = stage(752., 632.);
    let rect = state.fitted_rect(stage);
    assert!((rect.width() - 720.).abs() < 1e-3);
    assert!((rect.height() - 450.).abs() < 1e-3);
    assert!((rect.center() - stage.center()).length() < 1e-3);
}

#[test]
fn a_collapsed_stage_keeps_a_positive_scale() {
    let state = ResponsiveState::default();
    assert!(state.fit_scale(stage(0., 0.)) > 0.);
}

#[test]
fn emulation_marks_mobile_widths_and_rounds_scale() {
    let state = ResponsiveState::default();
    let emulation = state.emulation(0.4666);
    assert_eq!(
        emulation,
        Emulation {
            width: 390,
            height: 844,
            dpr: 3,
            mobile: true,
            scale_permille: 467,
        }
    );
    let metrics: serde_json::Value = serde_json::from_str(&emulation.metrics_params()).unwrap();
    assert_eq!(metrics["width"], 390);
    assert_eq!(metrics["deviceScaleFactor"], 3);
    assert_eq!(metrics["mobile"], true);
    assert!((metrics["scale"].as_f64().unwrap() - 0.467).abs() < 1e-9);
    let touch: serde_json::Value = serde_json::from_str(&emulation.touch_params()).unwrap();
    assert_eq!(touch["enabled"], true);
}

#[test]
fn desktop_widths_disable_touch() {
    let mut state = ResponsiveState::default();
    state.set_width(1280);
    let emulation = state.emulation(1.);
    assert!(!emulation.mobile);
    let touch: serde_json::Value = serde_json::from_str(&emulation.touch_params()).unwrap();
    assert_eq!(touch["enabled"], false);
}

#[test]
fn typed_sides_are_parsed_and_clamped() {
    assert_eq!(parse_side(" 390 "), Some(390));
    assert_eq!(parse_side("50"), Some(MIN_VIEWPORT));
    assert_eq!(parse_side("12a"), None);
    assert_eq!(parse_side(""), None);
    assert_eq!(parse_side("-5"), None);
}

#[test]
fn the_default_is_an_iphone_14() {
    let state = ResponsiveState::default();
    assert_eq!(state.preset_label(), "iPhone 14");
    assert_eq!((state.width, state.height, state.dpr), (390, 844, 3));
    assert!(state.is_mobile());
}

#[test]
fn quick_groups_cover_each_breakpoint_with_known_presets() {
    for (label, presets) in QUICK_GROUPS {
        let expected = match label {
            "Celular" => Breakpoint::Mobile,
            "Tablet" => Breakpoint::Tablet,
            "Desktop" => Breakpoint::Desktop,
            other => panic!("unexpected group {other}"),
        };
        for &index in presets {
            let preset = PRESETS[index];
            // iPad Pro sits on the desktop boundary but is still offered as a tablet.
            if preset.name != "iPad Pro" {
                assert_eq!(
                    Breakpoint::for_width(preset.width),
                    expected,
                    "{}",
                    preset.name
                );
            }
        }
    }
    assert_eq!(PRESETS[PHONE_PRESET].width, 390);
    assert_eq!(PRESETS[TABLET_PRESET].width, 768);
    assert_eq!(PRESETS[DESKTOP_PRESET].width, 1440);
}

#[test]
fn emulation_scale_may_exceed_one_on_high_dpi_windows() {
    let state = ResponsiveState::default();
    assert_eq!(state.emulation(1.25).scale_permille, 1250);
}
