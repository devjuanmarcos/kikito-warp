use warp_core::features::FeatureFlag;
use warpui::event::ModifiersState;

use super::*;
use crate::terminal::model::test_utils::block_size;
use crate::terminal::{SizeInfo, SizeUpdate, SizeUpdateReason};

/// A mock model in the alt screen, wide enough that the test lines don't wrap.
fn wide_alt_screen_model() -> TerminalModel {
    let mut model = TerminalModel::mock(None, None);
    let last_size = block_size().size;
    let new_size = SizeInfo::new_without_font_metrics(10, 80);
    model.resize(SizeUpdate {
        update_reason: SizeUpdateReason::Refresh,
        last_size,
        new_size,
        new_gap_height: None,
        natural_rows: new_size.rows(),
        natural_cols: new_size.columns(),
    });
    model.set_altscreen_active();
    model
}

fn link_open_modifiers() -> ModifiersState {
    ModifiersState {
        ctrl: true,
        cmd: true,
        ..Default::default()
    }
}

fn alt_screen_point(row: usize, col: usize) -> WithinModel<Point> {
    WithinModel::AltScreen(Point { row, col })
}

/// The line Claude Code prints in its full-screen (alt screen, mouse tracking) UI, with the URL
/// wrapped in an OSC 8 hyperlink that carries an `id` param.
const CLAUDE_CODE_LINK_LINE: &str = "\u{25CF} Card (#9438, Micael): \x1b]8;id=abc;https://portal.keener.io/card/9438\x1b\\https://portal.keener.io/card/9438\x1b]8;;\x1b\\";

#[test]
fn https_and_mailto_links_open_as_urls() {
    assert_eq!(
        link_open_target("https://portal.keener.io/card/9438"),
        Some(LinkOpenTarget::Url(
            "https://portal.keener.io/card/9438".to_owned()
        ))
    );
    assert_eq!(
        link_open_target("http://x.y/z"),
        Some(LinkOpenTarget::Url("http://x.y/z".to_owned()))
    );
    assert_eq!(
        link_open_target("mailto:dev@example.com"),
        Some(LinkOpenTarget::Url("mailto:dev@example.com".to_owned()))
    );
}

#[test]
fn targets_the_os_would_resolve_against_the_working_directory_are_rejected() {
    for target in [
        "",
        "   ",
        ".",
        "card/9438",
        "/card/9438",
        "portal.keener.io/card/9438",
        "C:\\Windows\\System32",
        "https://",
        "mailto:",
        "ms-settings:display",
        "search-ms:query=x",
        "javascript:alert(1)",
        "file://remote-host/share/file.txt",
    ] {
        assert_eq!(link_open_target(target), None, "target: {target:?}");
    }
}

#[test]
fn file_urls_open_as_absolute_local_paths() {
    #[cfg(windows)]
    let (uri, path) = ("file:///C:/Users/dev/notes.md", "C:\\Users\\dev\\notes.md");
    #[cfg(not(windows))]
    let (uri, path) = ("file:///home/dev/notes.md", "/home/dev/notes.md");

    assert_eq!(
        link_open_target(uri),
        Some(LinkOpenTarget::LocalPath(PathBuf::from(path)))
    );
}

#[test]
fn ctrl_click_on_osc8_link_in_mouse_tracking_tui_is_handled_by_warp() {
    let _flag = FeatureFlag::OscHyperlinks.override_enabled(true);
    let mut model = wide_alt_screen_model();
    // SGR mouse + button-event tracking, as enabled by Claude Code's full-screen UI.
    model.process_bytes("\x1b[?1002h\x1b[?1006h");
    model.process_bytes(CLAUDE_CODE_LINK_LINE);

    let on_url = alt_screen_point(0, 30);
    let (_, uri) = model
        .hyperlink_at_point(&on_url)
        .expect("the URL text carries the OSC 8 hyperlink");
    assert_eq!(uri, "https://portal.keener.io/card/9438");
    assert_eq!(
        link_open_target(&uri),
        Some(LinkOpenTarget::Url(uri.clone()))
    );

    assert!(is_link_open_click(&model, &on_url, &link_open_modifiers()));
    assert!(!is_link_open_click(
        &model,
        &on_url,
        &ModifiersState::default()
    ));
    assert!(!is_link_open_click(
        &model,
        &alt_screen_point(0, 4),
        &link_open_modifiers()
    ));
}

#[test]
fn ctrl_click_on_plain_detected_url_is_handled_by_warp() {
    let _flag = FeatureFlag::OscHyperlinks.override_enabled(true);
    let mut model = wide_alt_screen_model();
    model.process_bytes("see https://portal.keener.io/card/9438 now");

    assert!(model.hyperlink_at_point(&alt_screen_point(0, 10)).is_none());
    assert!(is_link_open_click(
        &model,
        &alt_screen_point(0, 10),
        &link_open_modifiers()
    ));
    assert!(!is_link_open_click(
        &model,
        &alt_screen_point(0, 1),
        &link_open_modifiers()
    ));
}
