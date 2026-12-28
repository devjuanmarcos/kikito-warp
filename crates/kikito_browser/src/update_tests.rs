use serde_json::json;

use super::*;

#[test]
fn version_numbers_ignore_describe_suffix_and_labels() {
    assert_eq!(version_numbers("v2026.12.19.1"), vec![2026, 12, 19, 1]);
    assert_eq!(
        version_numbers("v0.2026.06.09.19.54.dev_00-1912-g92b0acbd6"),
        vec![0, 2026, 6, 9, 19, 54]
    );
    assert!(version_numbers("g92b0acbd6").is_empty());
}

#[test]
fn newer_release_is_detected() {
    let installed = "v0.2026.06.09.19.54.dev_00-1912-g92b0acbd6";
    assert!(is_newer("v2026.12.19.1", installed));
    assert!(is_newer("v2026.12.19.2", "v2026.12.19.1"));
    assert!(!is_newer("v2026.12.19.1", "v2026.12.19.1-3-gabc1234"));
    assert!(!is_newer("v2026.12.18.1", "v2026.12.19.1"));
}

#[test]
fn summary_explains_an_installed_version_newer_than_the_release() {
    let ahead = summary("v2026.12.23.2", Some("v2026.12.26.0"));
    assert!(ahead.contains("mais nova que a última publicada"));
    assert!(summary("v2026.12.23.2", Some("v2026.12.23.2")).contains("última versão publicada"));
    assert!(summary("v2026.12.26.0", Some("v2026.12.23.2")).contains("Há atualização"));
    assert!(summary("v2026.12.26.0", None).contains("Não achei"));
}

#[test]
fn release_uses_installer_asset_and_its_digest() {
    let body = json!({
        "tag_name": "v2026.12.19.1",
        "name": "Kikito 2026.12.19",
        "body": "notas",
        "html_url": "https://github.com/o/r/releases/tag/v2026.12.19.1",
        "assets": [
            { "name": "notes.txt", "browser_download_url": "https://x/notes.txt", "size": 1 },
            {
                "name": "KikitoTerminalSetup.exe",
                "browser_download_url": "https://x/KikitoTerminalSetup.exe",
                "size": 42,
                "digest": "sha256:ABCDEF"
            }
        ]
    });
    let release = parse_release(&body).unwrap();
    assert_eq!(release.tag, "v2026.12.19.1");
    assert_eq!(release.asset_name, "KikitoTerminalSetup.exe");
    assert_eq!(release.asset_size, 42);
    assert_eq!(release.sha256.as_deref(), Some("ABCDEF"));
}

#[test]
fn release_without_installer_is_rejected() {
    let body =
        json!({ "tag_name": "v1", "assets": [{ "name": "a.zip", "browser_download_url": "u" }] });
    assert!(parse_release(&body).is_none());
}

#[test]
#[cfg(windows)]
fn update_requires_confirmation() {
    assert!(update(&json!({})).unwrap_err().contains("confirm"));
}

#[test]
fn file_hash_matches_known_digest() {
    let path = std::env::temp_dir().join("kikito-update-hash-test.txt");
    std::fs::write(&path, b"abc").unwrap();
    assert_eq!(
        file_sha256(&path).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let _ = std::fs::remove_file(path);
}
