use super::*;

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = command::blocking::Command::new("git")
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn repository() -> tempfile::TempDir {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Kikito Tests"]);
    git(root, &["config", "user.email", "tests@example.invalid"]);
    git(root, &["config", "core.autocrlf", "false"]);
    temporary
}

#[tokio::test]
async fn comparisons_read_complete_head_index_and_worktree_contents_without_writing() {
    let temporary = repository();
    let root = temporary.path();
    let path = Path::new("file with spaces.txt");
    std::fs::write(root.join(path), "unchanged context\nbase\nlast line").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    std::fs::write(root.join(path), "unchanged context\nstaged\nlast line").unwrap();
    git(root, &["add", "."]);
    std::fs::write(
        root.join(path),
        "unchanged context\nworking tree\nlast line",
    )
    .unwrap();
    let status_before = git(root, &["status", "--porcelain=v2"]);
    let staged = read_diff_contents(root, path, &GitDiffComparison::Staged)
        .await
        .unwrap();
    assert_eq!(
        staged.before.unwrap().bytes,
        b"unchanged context\nbase\nlast line"
    );
    assert_eq!(
        staged.after.unwrap().bytes,
        b"unchanged context\nstaged\nlast line"
    );
    let worktree = read_diff_contents(root, path, &GitDiffComparison::WorkingTree)
        .await
        .unwrap();
    assert_eq!(
        worktree.before.unwrap().bytes,
        b"unchanged context\nstaged\nlast line"
    );
    assert_eq!(
        worktree.after.unwrap().bytes,
        b"unchanged context\nworking tree\nlast line"
    );
    assert_eq!(git(root, &["status", "--porcelain=v2"]), status_before);
}

#[tokio::test]
async fn unborn_empty_file_is_present_and_deleted_file_is_absent() {
    let temporary = repository();
    let root = temporary.path();
    let path = Path::new("empty.txt");
    std::fs::write(root.join(path), b"").unwrap();
    git(root, &["add", "."]);
    let staged = read_diff_contents(root, path, &GitDiffComparison::Staged)
        .await
        .unwrap();
    assert!(staged.before.is_none());
    assert_eq!(staged.after.unwrap().text(), Some(""));
    git(root, &["commit", "-qm", "empty file"]);
    std::fs::remove_file(root.join(path)).unwrap();
    let deleted = read_diff_contents(root, path, &GitDiffComparison::WorkingTree)
        .await
        .unwrap();
    assert_eq!(deleted.before.unwrap().bytes, b"");
    assert!(deleted.after.is_none());
}

#[tokio::test]
async fn historical_root_and_rename_do_not_depend_on_current_file_contents() {
    let temporary = repository();
    let root = temporary.path();
    std::fs::write(root.join("old.txt"), "historical content\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "root"]);
    let first = git(root, &["rev-parse", "HEAD"]).trim().to_owned();
    git(root, &["mv", "old.txt", "new.txt"]);
    git(root, &["commit", "-qm", "rename"]);
    let second = git(root, &["rev-parse", "HEAD"]).trim().to_owned();
    std::fs::write(root.join("new.txt"), "current local content\n").unwrap();
    let initial = read_diff_contents(
        root,
        Path::new("old.txt"),
        &GitDiffComparison::Commit(first),
    )
    .await
    .unwrap();
    assert!(initial.before.is_none());
    assert_eq!(initial.after.unwrap().bytes, b"historical content\n");
    let renamed = read_diff_contents(
        root,
        Path::new("new.txt"),
        &GitDiffComparison::Commit(second),
    )
    .await
    .unwrap();
    assert_eq!(renamed.original_path, Some(PathBuf::from("old.txt")));
    assert_eq!(renamed.before.unwrap().bytes, b"historical content\n");
    assert_eq!(renamed.after.unwrap().bytes, b"historical content\n");
    assert_eq!(
        std::fs::read(root.join("new.txt")).unwrap(),
        b"current local content\n"
    );
}

#[tokio::test]
async fn binary_bytes_are_preserved_and_not_rendered_as_text() {
    let temporary = repository();
    let root = temporary.path();
    let path = Path::new("binary.dat");
    let bytes = [0, 255, 128, b'\n', 1];
    std::fs::write(root.join(path), bytes).unwrap();
    let contents = read_diff_contents(root, path, &GitDiffComparison::Untracked)
        .await
        .unwrap();
    assert!(contents.before.is_none());
    let after = contents.after.unwrap();
    assert_eq!(after.bytes, bytes);
    assert!(after.text().is_none());
    assert_eq!(std::fs::read(root.join(path)).unwrap(), bytes);
}

#[tokio::test]
async fn prepared_rename_compares_worktree_with_the_new_index_path() {
    let temporary = repository();
    let root = temporary.path();
    std::fs::write(root.join("old.txt"), "staged content\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "base"]);
    git(root, &["mv", "old.txt", "new.txt"]);
    std::fs::write(root.join("new.txt"), "local content\n").unwrap();
    let contents = read_diff_contents(root, Path::new("new.txt"), &GitDiffComparison::WorkingTree)
        .await
        .unwrap();
    assert!(contents.original_path.is_none());
    assert_eq!(contents.before.unwrap().bytes, b"staged content\n");
    assert_eq!(contents.after.unwrap().bytes, b"local content\n");
}

#[tokio::test]
async fn revision_comparison_and_prepared_deletion_preserve_local_edits() {
    let temporary = repository();
    let root = temporary.path();
    let path = Path::new("tracked.txt");
    std::fs::write(root.join(path), "first\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "first"]);
    let first = git(root, &["rev-parse", "HEAD"]).trim().to_owned();
    std::fs::write(root.join(path), "second\n").unwrap();
    git(root, &["commit", "-qam", "second"]);
    std::fs::write(root.join(path), "local edit\n").unwrap();
    let contents = read_diff_contents(
        root,
        path,
        &GitDiffComparison::Revisions {
            before: first,
            after: "HEAD".to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(contents.before.unwrap().bytes, b"first\n");
    assert_eq!(contents.after.unwrap().bytes, b"second\n");
    git(root, &["rm", "--cached", "tracked.txt"]);
    let deleted = read_diff_contents(root, path, &GitDiffComparison::Staged)
        .await
        .unwrap();
    assert_eq!(deleted.before.unwrap().bytes, b"second\n");
    assert!(deleted.after.is_none());
    assert_eq!(std::fs::read(root.join(path)).unwrap(), b"local edit\n");
}

#[tokio::test]
async fn unset_diff_attribute_keeps_text_looking_files_binary() {
    let temporary = repository();
    let root = temporary.path();
    std::fs::write(root.join(".gitattributes"), "*.dat -diff\n").unwrap();
    std::fs::write(root.join("data.dat"), "text looking binary\n").unwrap();
    let contents = read_diff_contents(root, Path::new("data.dat"), &GitDiffComparison::Untracked)
        .await
        .unwrap();
    assert!(contents.binary);
    assert_eq!(contents.after.unwrap().bytes, b"text looking binary\n");
}

#[tokio::test]
async fn dirty_submodule_is_a_gitlink_comparison_without_reading_directories_as_files() {
    let child = repository();
    std::fs::write(child.path().join("tracked.txt"), "committed\n").unwrap();
    git(child.path(), &["add", "."]);
    git(child.path(), &["commit", "-qm", "child"]);
    let revision = git(child.path(), &["rev-parse", "HEAD"]).trim().to_owned();
    let parent = repository();
    git(
        parent.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            child.path().to_str().unwrap(),
            "module",
        ],
    );
    git(parent.path(), &["commit", "-qm", "submodule"]);
    std::fs::write(parent.path().join("module/tracked.txt"), "dirty\n").unwrap();
    let contents = read_diff_contents(
        parent.path(),
        Path::new("module"),
        &GitDiffComparison::WorkingTree,
    )
    .await
    .unwrap();
    let before = contents.before.unwrap();
    let after = contents.after.unwrap();
    assert_eq!(before.mode, "160000");
    assert_eq!(after.mode, "160000");
    assert_eq!(
        before.bytes,
        format!("Subproject commit {revision}\n").as_bytes()
    );
    assert_eq!(
        after.bytes,
        format!("Subproject commit {revision}-dirty\n").as_bytes()
    );
    assert_eq!(
        std::fs::read(parent.path().join("module/tracked.txt")).unwrap(),
        b"dirty\n"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn worktree_mode_respects_git_filemode_and_symlinks_preserve_link_contents() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let temporary = repository();
    let root = temporary.path();
    std::fs::write(root.join("script.sh"), "exit 0\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "script"]);
    std::fs::set_permissions(
        root.join("script.sh"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    git(root, &["config", "core.filemode", "true"]);
    let changed = read_diff_contents(
        root,
        Path::new("script.sh"),
        &GitDiffComparison::WorkingTree,
    )
    .await
    .unwrap();
    assert_eq!(changed.before.unwrap().mode, "100644");
    assert_eq!(changed.after.unwrap().mode, "100755");
    git(root, &["config", "core.filemode", "false"]);
    let ignored = read_diff_contents(
        root,
        Path::new("script.sh"),
        &GitDiffComparison::WorkingTree,
    )
    .await
    .unwrap();
    assert_eq!(ignored.after.unwrap().mode, "100644");
    symlink("script.sh", root.join("link")).unwrap();
    let link = read_diff_contents(root, Path::new("link"), &GitDiffComparison::Untracked)
        .await
        .unwrap();
    let after = link.after.unwrap();
    assert_eq!(after.mode, "120000");
    assert_eq!(after.bytes, b"script.sh");
    git(root, &["add", "link"]);
    git(root, &["commit", "-qm", "link"]);
    std::fs::remove_file(root.join("link")).unwrap();
    std::fs::write(root.join("link"), "regular replacement\n").unwrap();
    let replacement = read_diff_contents(root, Path::new("link"), &GitDiffComparison::WorkingTree)
        .await
        .unwrap();
    assert_eq!(replacement.before.unwrap().mode, "120000");
    let after = replacement.after.unwrap();
    assert_eq!(after.mode, "100644");
    assert_eq!(after.bytes, b"regular replacement\n");
}

#[cfg(windows)]
#[tokio::test]
async fn emulated_symlink_keeps_link_mode_without_following_its_target() {
    let temporary = repository();
    let root = temporary.path();
    git(root, &["config", "core.symlinks", "false"]);
    std::fs::write(root.join("target.txt"), "target contents\n").unwrap();
    std::fs::write(root.join("link"), "target.txt").unwrap();
    let blob = git(root, &["hash-object", "-w", "link"]).trim().to_owned();
    git(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{blob},link"),
        ],
    );
    git(root, &["commit", "-qm", "emulated symlink"]);
    let contents = read_diff_contents(root, Path::new("link"), &GitDiffComparison::WorkingTree)
        .await
        .unwrap();
    assert_eq!(contents.before.unwrap().mode, "120000");
    let after = contents.after.unwrap();
    assert_eq!(after.mode, "120000");
    assert_eq!(after.bytes, b"target.txt");
    assert_eq!(
        std::fs::read(root.join("target.txt")).unwrap(),
        b"target contents\n"
    );
}
