use super::*;

#[test]
fn numstat_counts_binary_and_renames_once_and_preserves_path_delimiters() {
    assert_eq!(
        parse_numstat(concat!(
            "2\t3\tordinary.txt\0",
            "-\t-\tbinary.dat\0",
            "0\t0\t\0old.txt\0new.txt\0",
            "1\t0\tpath\twith\nseparators\0"
        )),
        Ok((4, 3, 3))
    );
    assert_eq!(parse_numstat(""), Ok((0, 0, 0)));
    for malformed in ["2\t3\0", "0\t0\t\0old.txt\0", "x\t0\tfile\0"] {
        assert_eq!(parse_numstat(malformed), Err(GitError::InvalidOutput));
    }
}

#[tokio::test]
async fn merge_details_use_first_parent_and_ignore_worktree_edits() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let git = |arguments: &[&str]| {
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
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Kikito Tests"]);
    git(&["config", "user.email", "tests@example.invalid"]);
    git(&["config", "core.autocrlf", "false"]);
    git(&["config", "commit.gpgsign", "false"]);
    std::fs::write(root.join("base.txt"), "base\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "base"]);
    git(&["checkout", "-qb", "feature"]);
    std::fs::write(root.join("feature.txt"), "one\ntwo\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "feature"]);
    git(&["checkout", "-q", "main"]);
    let message = "Merge feature\n\nFull merge description.";
    git(&["merge", "--no-ff", "-qm", message, "feature"]);
    std::fs::write(root.join("feature.txt"), "uncommitted\n").unwrap();
    let before = git(&["status", "--porcelain=v1"]);
    let details = read_commit_details(root, "HEAD").await.unwrap();
    assert_eq!(
        details,
        GitCommitDetails {
            message: message.to_owned(),
            files: 1,
            insertions: 2,
            deletions: 0
        }
    );
    assert_eq!(git(&["status", "--porcelain=v1"]), before);
}
