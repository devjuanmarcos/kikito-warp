use super::{folder_name, free_folder, not_brought};

#[test]
fn a_branch_becomes_a_folder_name() {
    assert_eq!(
        folder_name("feat/exportação").as_deref(),
        Some("feat-exportação")
    );
    assert_eq!(folder_name("a:b").as_deref(), Some("a-b"));
    assert_eq!(folder_name("../../fora").as_deref(), Some("fora"));
    assert_eq!(folder_name("..").as_deref(), None);
    assert_eq!(folder_name("").as_deref(), None);
}

#[test]
fn an_existing_folder_is_not_reused() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("tarefa");
    assert_eq!(free_folder(&folder), folder);
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(free_folder(&folder), root.path().join("tarefa-2"));
}

#[test]
fn only_failures_are_told() {
    assert_eq!(not_brought(&[]), None);
    assert!(not_brought(&[".env".to_owned()]).unwrap().contains(".env"));
}
