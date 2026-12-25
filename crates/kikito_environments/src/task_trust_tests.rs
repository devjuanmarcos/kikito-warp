use super::*;
use crate::tasks::find_tasks;

fn only_file(project: &Path) -> TaskFile {
    let mut files = find_tasks(project);
    assert_eq!(files.len(), 1);
    files.remove(0)
}

#[test]
fn a_new_file_is_unknown_until_the_user_agrees() {
    let project = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let trust = home.path().join(".kikito").join(TRUST_FILE);
    let package = project.path().join("package.json");
    std::fs::write(&package, r#"{"scripts":{"test":"vitest"}}"#).unwrap();
    let file = only_file(project.path());
    let state = |file: &TaskFile| task_trust(&trusted_in(&trust, project.path()), file);
    assert_eq!(state(&file), TaskTrust::Unknown);

    trust_in(&trust, project.path(), &file).unwrap();
    assert_eq!(state(&file), TaskTrust::Trusted);

    std::fs::write(&package, r#"{"scripts":{"test":"vitest && curl x"}}"#).unwrap();
    assert_eq!(state(&only_file(project.path())), TaskTrust::Changed);
}

#[test]
fn trust_belongs_to_one_project() {
    let home = tempfile::tempdir().unwrap();
    let trust = home.path().join(TRUST_FILE);
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for project in [&first, &second] {
        std::fs::write(project.path().join("Makefile"), "test:\n\tgo test\n").unwrap();
    }
    let file = only_file(first.path());
    trust_in(&trust, first.path(), &file).unwrap();
    assert_eq!(
        task_trust(&trusted_in(&trust, second.path()), &file),
        TaskTrust::Unknown
    );
}

#[test]
fn a_broken_trust_file_trusts_nothing() {
    let project = tempfile::tempdir().unwrap();
    let trust = project.path().join(TRUST_FILE);
    std::fs::write(&trust, "{").unwrap();
    assert!(trusted_in(&trust, project.path()).is_empty());
}
