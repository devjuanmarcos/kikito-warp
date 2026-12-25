use serde_json::json;

use super::*;

const CLAUDE_KEY: &str = "MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAjU1XnLPoasGVmZU42K3h6S+sQhkogfcoLPbIcrWH5Oo8QoInBIugkew/7cWaEFySyQrkaEBe1fjeS/rlAqd3r778dKcTvDZcXmj0VVX0Fi1i8tnkarurceGKGdVxfkL7e30nwfgwoPxj3H8OQbsbxFcBWGVtcFekmdpiyaxwz6o4yXIWColfAxh9K2yToOZkoAS5GvgGvTexiCh1gYy++eFdk6C61mcFsyDdoGQtduhGEaX0zZ9uAW1jX4JTPmHV3kEFrZu/WVBl7Obw+Jk/osoHMdmghVNy6SCB8/6mcgmxkP9buPrNUZgYP6n0x5dqEJ2Ecww/lb1Zd4nQf4XGOwIDAQAB";

fn install(data: &Path, name: &str, manifest: Value, files: &[&str]) {
    let folder = data.join(EXTENSIONS_DIR).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
    for file in files {
        std::fs::write(folder.join(file), "").unwrap();
    }
}

#[test]
fn claude_opens_its_undeclared_side_panel_under_its_store_id() {
    let data = tempfile::tempdir().unwrap();
    install(
        data.path(),
        "claude",
        json!({
            "name": "Claude",
            "key": CLAUDE_KEY,
            "permissions": ["sidePanel", "tabs"],
            "icons": { "16": "missing.png", "128": "icon-128.png" },
            "action": { "default_title": "Open Claude" },
        }),
        &["sidepanel.html", "icon-128.png"],
    );
    let folder = data.path().join(EXTENSIONS_DIR).join("claude");
    assert!(installed(data.path())[0].needs_native_side_panel());
    assert_eq!(
        installed(data.path()),
        vec![BrowserExtension {
            id: "fcoeoabgfenejglbffodgkkbkcdhcgfn".to_owned(),
            name: "Claude".to_owned(),
            icon: Some(folder.join("icon-128.png")),
            panel: "sidepanel.html".to_owned(),
        }]
    );
}

#[test]
fn popups_are_offered_and_extensions_without_a_page_are_not() {
    let data = tempfile::tempdir().unwrap();
    install(
        data.path(),
        "popup",
        json!({ "name": "__MSG_name__", "action": { "default_popup": "popup.html" } }),
        &[],
    );
    install(data.path(), "content-only", json!({ "name": "Quiet" }), &[]);
    install(data.path(), "broken", json!([]), &["sidepanel.html"]);

    let extensions = installed(data.path());
    assert_eq!(extensions.len(), 1);
    assert_eq!(extensions[0].name, "popup");
    assert_eq!(extensions[0].panel, "popup.html");
    assert_eq!(extensions[0].icon, None);
    assert!(!extensions[0].needs_native_side_panel());
}
