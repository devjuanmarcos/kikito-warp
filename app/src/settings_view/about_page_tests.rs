use std::path::{MAIN_SEPARATOR, PathBuf};

use super::*;

fn release_build() -> BuildInfo {
    BuildInfo {
        version: Some("v0.2026.06.09.19.54.dev_00"),
        channel: Channel::Oss,
        os: "windows",
        arch: "x86_64",
        commit: Some("92b0acbd6"),
        date: Some("2026-12-01"),
    }
}

fn dev_build() -> BuildInfo {
    BuildInfo {
        version: None,
        commit: None,
        date: None,
        ..release_build()
    }
}

fn sample_diagnostics() -> Diagnostics {
    Diagnostics {
        system: Some("Windows 11 Pro 26300".to_owned()),
        graphics_backend: Some("DirectX 12".to_owned()),
        webview2_version: Some("131.0.2903.70".to_owned()),
        scale_percent: Some(125),
        zoom_percent: 110,
        data_profile: None,
    }
}

#[test]
fn summary_line_lists_every_embedded_build_fact() {
    assert_eq!(
        release_build().summary_line(),
        "v0.2026.06.09.19.54.dev_00 · OSS · Windows x64 · 92b0acbd6 · 2026-12-01"
    );
}

#[test]
fn summary_line_omits_facts_the_build_did_not_embed() {
    assert_eq!(
        dev_build().summary_line(),
        "desenvolvimento · OSS · Windows x64"
    );
}

#[test]
fn diagnostics_rows_fall_back_to_readable_values() {
    let rows = Diagnostics::default().rows();
    assert_eq!(
        rows,
        vec![
            ("Sistema", "Indisponível".to_owned()),
            ("Backend gráfico", "Indisponível".to_owned()),
            ("Motor do navegador", "WebView2 não detectado".to_owned()),
            ("Escala e zoom", "Indisponível · zoom 0%".to_owned()),
            ("Perfil de dados", "Padrão".to_owned()),
        ]
    );
}

#[test]
fn diagnostics_text_contains_build_environment_and_folders() {
    let folders = [
        (
            "Configurações",
            Some("%USERPROFILE%\\settings.toml".to_owned()),
        ),
        ("Logs", None),
    ];
    let text = diagnostics_text(&release_build(), &sample_diagnostics(), &folders);
    assert_eq!(
        text,
        "Kikito Terminal\n\
         Versão: v0.2026.06.09.19.54.dev_00\n\
         Canal: OSS\n\
         Plataforma: Windows x64\n\
         Commit: 92b0acbd6\n\
         Data do commit: 2026-12-01\n\
         Sistema: Windows 11 Pro 26300\n\
         Backend gráfico: DirectX 12\n\
         Motor do navegador: WebView2 131.0.2903.70\n\
         Escala e zoom: 125% · zoom 110%\n\
         Perfil de dados: Padrão\n\
         \n\
         Pastas:\n\
         Configurações: %USERPROFILE%\\settings.toml\n\
         Logs: Indisponível"
    );
}

#[test]
fn display_path_hides_the_home_directory() {
    let home = PathBuf::from("home-dir");
    let path = home.join("config").join("settings.toml");
    assert_eq!(
        display_path(&path, Some(&home)),
        format!("{HOME_PLACEHOLDER}{MAIN_SEPARATOR}config{MAIN_SEPARATOR}settings.toml")
    );
    assert_eq!(display_path(&home, Some(&home)), HOME_PLACEHOLDER);
}

#[test]
fn display_path_keeps_paths_outside_home() {
    let path = PathBuf::from("elsewhere").join("warp.sqlite");
    assert_eq!(
        display_path(&path, Some(&PathBuf::from("home-dir"))),
        path.display().to_string()
    );
    assert_eq!(display_path(&path, None), path.display().to_string());
}

#[test]
fn source_code_points_at_the_built_commit_without_dirty_marker() {
    let dirty = BuildInfo {
        commit: Some("92b0acbd6-dirty"),
        ..release_build()
    };
    assert_eq!(
        source_code_url(&dirty),
        "https://github.com/devjuanmarcos/kikito-warp/tree/92b0acbd6"
    );
    assert_eq!(
        source_code_url(&dev_build()),
        "https://github.com/devjuanmarcos/kikito-warp"
    );
}

#[test]
fn release_notes_link_to_exact_tags_only() {
    assert_eq!(
        release_notes_url(&release_build()),
        "https://github.com/devjuanmarcos/kikito-warp/releases/tag/v0.2026.06.09.19.54.dev_00"
    );
    let described = BuildInfo {
        version: Some("v0.2026.06.09.19.54.dev_00-1912-g92b0acbd6"),
        ..release_build()
    };
    let bare_hash = BuildInfo {
        version: Some("92b0acbd6"),
        ..release_build()
    };
    for build in [described, bare_hash, dev_build()] {
        assert_eq!(
            release_notes_url(&build),
            "https://github.com/devjuanmarcos/kikito-warp/releases"
        );
    }
}

#[test]
fn webview2_version_detection_rejects_placeholders() {
    assert!(is_installed_webview2_version("131.0.2903.70"));
    assert!(!is_installed_webview2_version(""));
    assert!(!is_installed_webview2_version(" "));
    assert!(!is_installed_webview2_version("0.0.0.0"));
}
