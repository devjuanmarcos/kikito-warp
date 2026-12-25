use std::fs;

use super::*;

const URL: &str = "https://claude.ai/artifact/abc";

#[test]
fn known_artifacts_can_be_linked_by_url_alone() {
    let mut catalog = Catalog::default();
    let listed = Design::new(URL, "Kikito", DesignKind::DesignSystem, None).unwrap();
    catalog.sync(vec![listed.clone()], false, Utc::now());
    let arguments = json!({ "artifacts": [{ "url": URL }, { "url": "https://evil.com/x" }] });
    let (designs, rejected) = parse_artifacts(&arguments, &catalog).unwrap();
    assert_eq!(designs, [listed]);
    assert_eq!(rejected, ["https://evil.com/x"]);
}

#[test]
fn project_root_skips_the_home_catalog_folder() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("projeto");
    let inner = project.join("src");
    fs::create_dir_all(home.path().join(".kikito")).unwrap();
    fs::create_dir_all(&inner).unwrap();
    assert_eq!(project_root(&inner, Some(home.path())), inner);
    fs::create_dir_all(project.join(".kikito")).unwrap();
    assert_eq!(project_root(&inner, Some(home.path())), project);
}

#[test]
fn linking_reports_the_main_design_system() {
    let project = tempfile::tempdir().unwrap();
    let arguments = json!({
        "project": project.path(),
        "artifacts": [{ "url": URL, "title": "DS", "type": "Design System" }],
    });
    let result: Value = serde_json::from_str(&link(&arguments).unwrap()).unwrap();
    assert_eq!(result["main_design_system"]["url"], URL);
    let arguments = json!({ "project": project.path(), "urls": [URL] });
    let result: Value = serde_json::from_str(&unlink(&arguments).unwrap()).unwrap();
    assert_eq!(result["removed"], 1);
    assert_eq!(result["linked"], json!([]));
}

#[test]
fn unlinking_what_is_not_linked_is_an_error() {
    let project = tempfile::tempdir().unwrap();
    for url in ["lixo", URL] {
        let arguments = json!({ "project": project.path(), "urls": [url] });
        assert!(unlink(&arguments).unwrap_err().contains("designs_list"));
    }
}

#[test]
fn the_account_is_searched_by_title_and_type() {
    let mut catalog = Catalog::default();
    let design = |id: &str, title: &str, kind| {
        Design::new(&format!("{URL}{id}"), title, kind, None).unwrap()
    };
    let system = design("1", "Loja Azul", DesignKind::DesignSystem);
    catalog.sync(
        vec![system.clone(), design("2", "Loja", DesignKind::default())],
        false,
        Utc::now(),
    );
    assert_eq!(search_catalog(&catalog, "loja").len(), 2);
    assert_eq!(search_catalog(&catalog, "LOJA design system"), [&system]);
    assert!(search_catalog(&catalog, "outra").is_empty());
}
