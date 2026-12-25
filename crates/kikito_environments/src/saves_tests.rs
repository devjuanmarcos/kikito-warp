use super::*;

fn repository() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let started = Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(folder.path())
        .status()
        .unwrap();
    assert!(started.success());
    folder
}

#[test]
fn tool_folders_and_temporary_files_are_not_watched() {
    let project = Path::new("/casa/.copias/site");
    let is_watched = |path: &str| is_watched(project, &project.join(path));
    for path in [
        "src/main.rs",
        "web/ios/App.swift",
        ".eslintrc",
        "build/a.js",
    ] {
        assert!(is_watched(path), "{path}");
    }
    for path in [
        ".git/index",
        "web/node_modules/a/index.js",
        "target/debug/x",
        ".next/server/a.js",
        "src/main.rs~",
        "src/.main.rs.swp",
        "node_modules",
    ] {
        assert!(!is_watched(path), "{path}");
    }
    assert!(!super::is_watched(project, Path::new("/outra/a.rs")));
}

#[test]
fn the_same_content_is_not_a_change() {
    let project = repository();
    let file = project.path().join("a.rs");
    let mut saved = SavedFiles::default();
    let mut changed = || saved.changed(project.path(), [file.clone()]).len();
    fs::write(&file, "1").unwrap();
    assert_eq!(changed(), 1);
    fs::write(&file, "1").unwrap();
    assert_eq!(changed(), 0);
    fs::write(&file, "2").unwrap();
    assert_eq!(changed(), 1);
    fs::remove_file(&file).unwrap();
    assert_eq!(changed(), 1);
}

#[test]
fn what_git_ignores_is_not_a_change() {
    let project = repository();
    fs::write(project.path().join(".gitignore"), "gerado/\n").unwrap();
    fs::create_dir(project.path().join("gerado")).unwrap();
    let (source, generated) = (
        project.path().join("a.rs"),
        project.path().join("gerado/b.rs"),
    );
    fs::write(&source, "1").unwrap();
    fs::write(&generated, "1").unwrap();
    let changed = SavedFiles::default().changed(project.path(), [generated, source.clone()]);
    assert_eq!(changed, [source]);
}
