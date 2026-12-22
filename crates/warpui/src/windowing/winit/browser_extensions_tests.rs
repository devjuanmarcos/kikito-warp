use super::*;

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

#[test]
fn only_well_formed_extension_ids_are_accepted() {
    assert!(is_extension_id("fcoeoabgfenejglbffodgkkbkcdhcgfn"));
    assert!(!is_extension_id("fcoeoabgfenejglbffodgkkbkcdhcgf"));
    assert!(!is_extension_id("fcoeoabgfenejglbffodgkkbkcdhcgf/"));
    assert!(!is_extension_id("zcoeoabgfenejglbffodgkkbkcdhcgfn"));
}

#[test]
fn panel_script_quotes_its_values() {
    let script = panel_url_script("a\"b.html", "x\\y");
    assert!(script.contains(r#"new URL("a\"b.html", location.origin)"#));
    assert!(script.contains(r#"entry.id === "x\\y""#));
}
