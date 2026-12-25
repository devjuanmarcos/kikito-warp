use std::path::Path;

use command::blocking::Command;

use super::{describe, go_back, parse, read_movements};
use crate::local_git::GitError;

fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit(folder: &Path, text: &str) -> String {
    std::fs::write(folder.join("a.txt"), text).unwrap();
    git(folder, &["add", "a.txt"]);
    git(folder, &["commit", "-qm", text]);
    git(folder, &["rev-parse", "HEAD"])
}

fn repository() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    git(folder.path(), &["init", "-q", "-b", "main"]);
    git(folder.path(), &["config", "user.name", "Kikito Tests"]);
    git(
        folder.path(),
        &["config", "user.email", "tests@example.invalid"],
    );
    git(folder.path(), &["config", "core.autocrlf", "false"]);
    folder
}

#[test]
fn describes_what_git_wrote() {
    let commit = "3f2a9c1000000000000000000000000000000000";
    for (message, kind, detail) in [
        ("commit: feat: ação", "Commit", "feat: ação"),
        ("commit (amend): c3", "Commit refeito", "c3"),
        ("merge feat/x: Fast-forward", "Merge", "feat/x"),
        ("pull: Fast-forward", "Pull", ""),
        (
            &format!("reset: moving to {commit}"),
            "Reset",
            "para 3f2a9c1",
        ),
        ("reset: moving to HEAD~1", "Reset", "para HEAD~1"),
        (
            &format!("rebase (finish): refs/heads/main onto {commit}"),
            "Rebase",
            "sobre 3f2a9c1",
        ),
        ("outra coisa", "Movimento", "outra coisa"),
    ] {
        assert_eq!(describe(message), (kind, detail.to_owned()), "{message}");
    }
}

#[test]
fn the_first_entry_has_nothing_before_it() {
    let output = "b\0main@{20}\0commit: dois\0a\0main@{10}\0commit (initial): um";
    let movements = parse(output);
    assert_eq!(movements.len(), 1);
    assert_eq!(movements[0].before, "a");
    assert_eq!(movements[0].time_ms, 20_000);
    assert!(parse("").is_empty());
}

#[tokio::test]
async fn goes_back_keeps_uncommitted_files_and_can_be_undone() {
    let folder = repository();
    let root = folder.path();
    let first = commit(root, "um");
    let second = commit(root, "dois");
    std::fs::write(root.join("novo.txt"), "sem commit").unwrap();

    let movements = read_movements(root).await.unwrap();
    assert_eq!(movements.len(), 1);
    assert_eq!(movements[0].before, first);
    go_back(root, "main", &second, &first).await.unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD"]), first);
    assert!(root.join("novo.txt").is_file());

    let movements = read_movements(root).await.unwrap();
    assert_eq!(
        (movements[0].kind, &movements[0].before),
        ("Reset", &second)
    );
    go_back(root, "main", &first, &second).await.unwrap();
    assert_eq!(git(root, &["rev-parse", "HEAD"]), second);
}

#[tokio::test]
async fn refuses_instead_of_losing_work() {
    let folder = repository();
    let root = folder.path();
    let first = commit(root, "um");
    let second = commit(root, "dois");
    assert_eq!(
        go_back(root, "main", &first, &first).await,
        Err(GitError::BranchMoved)
    );
    std::fs::write(root.join("a.txt"), "sem commit").unwrap();
    let error = go_back(root, "main", &second, &first)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("alterações locais"), "{error}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "sem commit"
    );
    git(root, &["restore", "a.txt"]);
    git(root, &["checkout", "-q", "--detach"]);
    assert!(read_movements(root).await.unwrap().is_empty());
}
