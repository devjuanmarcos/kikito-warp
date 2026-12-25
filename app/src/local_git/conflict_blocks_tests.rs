use std::path::Path;

use command::blocking::Command;

use super::{ConflictChoice, locate, read_conflicts, resolve_block, resolve_text};
use crate::local_git::{GitError, read_status};

const TWO: &str = "a\r\n<<<<<<< HEAD\r\num\r\n=======\r\ndois\r\n>>>>>>> feat/x\r\nmeio\r\n\
                   <<<<<<< HEAD\r\n||||||| base\r\nvelho\r\n=======\r\ntrês\r\n>>>>>>> feat/x\r\nfim";

fn blocks(text: &str) -> Vec<super::ConflictBlock> {
    locate(text)
        .unwrap()
        .into_iter()
        .map(|entry| entry.block)
        .collect()
}

#[test]
fn reads_both_sides_and_ignores_the_base() {
    let blocks = blocks(TWO);
    assert_eq!(blocks.len(), 2);
    assert_eq!((blocks[0].line, blocks[1].line), (2, 8));
    assert_eq!(blocks[0].ours, "um\r\n");
    assert_eq!(blocks[0].theirs_name, "feat/x");
    assert_eq!(
        (blocks[1].ours.as_str(), blocks[1].theirs.as_str()),
        ("", "três\r\n")
    );
}

#[test]
fn replaces_only_the_chosen_block() {
    let first = blocks(TWO).remove(0);
    let text = resolve_text(TWO, &first, ConflictChoice::Both).unwrap();
    assert!(text.starts_with("a\r\num\r\ndois\r\nmeio\r\n<<<<<<< HEAD"));
    assert!(text.ends_with("fim"));
    // The other block moved up, so the one read before no longer matches.
    assert!(resolve_text(&text, &blocks(TWO)[1], ConflictChoice::Theirs).is_none());
    let text = resolve_text(&text, &blocks(&text)[0], ConflictChoice::Theirs).unwrap();
    assert_eq!(text, "a\r\num\r\ndois\r\nmeio\r\ntrês\r\nfim");
    assert!(blocks(&text).is_empty());
}

#[test]
fn leaves_unpaired_markers_and_lookalikes_alone() {
    assert!(locate("<<<<<<< HEAD\num\n=======\n").is_none());
    assert!(blocks("título\n=======\n<<<<<<<< oito\n").is_empty());
}

fn git(folder: &Path, arguments: &[&str], expect_success: bool) {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), expect_success, "{output:?}");
}

#[tokio::test]
async fn resolves_a_real_merge_block_by_block() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let file = root.join("a.txt");
    git(root, &["init", "-q", "-b", "main"], true);
    git(root, &["config", "user.name", "Kikito Tests"], true);
    git(
        root,
        &["config", "user.email", "tests@example.invalid"],
        true,
    );
    git(root, &["config", "core.autocrlf", "false"], true);
    for (branch, text) in [
        ("main", "base\n"),
        ("outra", "deles\n"),
        ("main", "nossa\n"),
    ] {
        if branch == "outra" {
            git(root, &["switch", "-qc", branch], true);
        } else if text == "nossa\n" {
            git(root, &["switch", "-q", branch], true);
        }
        std::fs::write(&file, text).unwrap();
        git(root, &["add", "a.txt"], true);
        git(root, &["commit", "-qm", text.trim()], true);
    }
    git(root, &["merge", "-q", "outra"], false);

    let conflicted = read_status(root).await.unwrap().conflicted;
    let conflicts = read_conflicts(root, &conflicted);
    let block = conflicts[0].blocks.as_ref().unwrap()[0].clone();
    assert_eq!(
        (block.ours.as_str(), block.theirs.as_str()),
        ("nossa\n", "deles\n")
    );
    let path = Path::new("a.txt");
    resolve_block(root, path, &block, ConflictChoice::Theirs)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "deles\n");
    assert_eq!(
        read_conflicts(root, &conflicted)[0].blocks,
        Some(Vec::new())
    );
    assert_eq!(
        resolve_block(root, path, &block, ConflictChoice::Ours).await,
        Err(GitError::ConflictChanged)
    );
}
