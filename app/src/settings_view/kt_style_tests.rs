use warp_core::ui::theme::{Fill, WarpTheme, mock_terminal_colors};
use warpui::color::ColorU;
use warpui::keymap::Keystroke;

use super::*;

fn theme(background: u32, foreground: u32) -> WarpTheme {
    WarpTheme::new(
        Fill::Solid(ColorU::from_u32(background)),
        ColorU::from_u32(foreground),
        Fill::Solid(ColorU::from_u32(0x19AAD8FF)),
        None,
        None,
        mock_terminal_colors(),
        None,
        Some("kt-style-test".to_string()),
    )
}

fn dark() -> WarpTheme {
    theme(0x050505FF, 0xFFFFFFFF)
}

fn labels(source: &str) -> Vec<String> {
    keystroke_labels(&Keystroke::parse(source).unwrap())
}

#[test]
fn text_tokens_are_foreground_at_design_opacities() {
    let theme = dark();
    assert_eq!(t_main(&theme), theme.foreground().with_opacity(90));
    assert_eq!(t_sub(&theme), theme.foreground().with_opacity(60));
    assert_eq!(t_hint(&theme), theme.foreground().with_opacity(40));
    assert_eq!(outline(&theme), fg_overlay(&theme, 10));
    assert_eq!(on_accent(&theme), theme.background());
}

#[test]
fn neutral_steps_match_the_dark_design_palette() {
    let theme = dark();
    let solid = |percent| neutral(&theme, percent).into_solid();
    let close = |actual: ColorU, expected: u32| {
        let expected = ColorU::from_u32(expected);
        let channels = [
            (actual.r, expected.r),
            (actual.g, expected.g),
            (actual.b, expected.b),
        ];
        channels
            .iter()
            .all(|&(a, e)| (i16::from(a) - i16::from(e)).abs() <= 2)
            && actual.a == 255
    };
    assert!(close(solid(5), 0x121212FF), "n1 was {:?}", solid(5));
    assert!(close(solid(10), 0x1E1E1EFF), "n2 was {:?}", solid(10));
    assert!(close(solid(15), 0x2B2B2BFF), "n3 was {:?}", solid(15));
    assert!(close(solid(20), 0x373737FF), "n4 was {:?}", solid(20));
}

#[test]
fn neutral_follows_light_themes() {
    let theme = theme(0xFFFFFFFF, 0x000000FF);
    let n4 = neutral(&theme, 20).into_solid();
    assert!(n4.r < 0xFF && n4.r > 0xB0, "n4 on light was {n4:?}");
}

#[test]
fn tag_tones_derive_from_theme_status_colors() {
    let theme = dark();
    assert_eq!(TagTone::Neutral.text(&theme), t_sub(&theme));
    assert_eq!(TagTone::Neutral.border(&theme), outline(&theme));
    assert_eq!(
        TagTone::Ok.border(&theme),
        Fill::Solid(theme.ui_green_color()).with_opacity(50)
    );
    assert_eq!(
        TagTone::Warn.text(&theme),
        Fill::Solid(theme.ui_yellow_color())
    );
    assert_eq!(
        TagTone::Warn.row_background(&theme),
        Some(Fill::Solid(theme.ui_yellow_color()).with_opacity(8))
    );
    assert_eq!(TagTone::Ok.row_background(&theme), None);
}

#[test]
fn keystroke_labels_use_windows_names_in_modifier_order() {
    assert_eq!(labels("ctrl-shift-P"), ["Ctrl", "Shift", "P"]);
    assert_eq!(labels("shift-alt-ctrl-K"), ["Ctrl", "Alt", "Shift", "K"]);
    assert_eq!(labels("cmd-meta-a"), ["Win", "Meta", "A"]);
    assert_eq!(labels("ctrl-`"), ["Ctrl", "`"]);
}

#[test]
fn keystroke_labels_name_special_keys() {
    assert_eq!(labels("ctrl-enter"), ["Ctrl", "Enter"]);
    assert_eq!(labels("escape"), ["Esc"]);
    assert_eq!(labels("alt-up"), ["Alt", "↑"]);
    assert_eq!(labels("ctrl-pagedown"), ["Ctrl", "PgDn"]);
    assert_eq!(labels("shift-f12"), ["Shift", "F12"]);
    assert_eq!(labels("ctrl-space"), ["Ctrl", "Espaço"]);
}

#[test]
fn control_sizes_match_the_design() {
    assert_eq!(KbdSize::Small.height(), 16.);
    assert_eq!(KbdSize::Row.height(), 20.);
    assert_eq!(search_field_padding(28.), 8.);
    assert_eq!(search_field_padding(30.), 10.);
    assert_eq!(ROW_MIN_HEIGHT, 52.);
    assert_eq!(SELECT_HEIGHT, 28.);
    assert_eq!(TAG_HEIGHT, 18.);
}
