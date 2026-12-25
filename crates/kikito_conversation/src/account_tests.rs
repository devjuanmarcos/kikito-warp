use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::accounts;

fn home(folders: &[&str]) -> TempDir {
    let home = TempDir::new().unwrap();
    for folder in folders {
        fs::create_dir_all(home.path().join(folder)).unwrap();
    }
    home
}

fn names(home: &Path, default: &Path) -> Vec<String> {
    accounts(home, default)
        .into_iter()
        .map(|account| account.name)
        .collect()
}

#[test]
fn finds_the_accounts_beside_the_usual_one_and_the_ones_kept_together() {
    let home = home(&[
        ".claude/projects",
        ".claude-work/projects",
        ".claude-profiles/pessoal/projects",
        ".claude-profiles/Face/projects",
        ".claude-profiles/vazia",
        ".claude-backup",
        "other/projects",
    ]);

    assert_eq!(
        names(home.path(), &home.path().join(".claude")),
        ["Padrão", "Face", "pessoal", "work"]
    );
}

#[test]
fn the_default_account_is_listed_once_wherever_it_is() {
    let home = home(&[".claude/projects", ".claude-profiles/work/projects"]);
    let written_another_way = home
        .path()
        .join(".claude-profiles/../.claude-profiles/work");
    assert_eq!(names(home.path(), &written_another_way), ["Padrão", "work"]);

    let elsewhere = TempDir::new().unwrap();
    assert_eq!(
        names(home.path(), &elsewhere.path().join("empresa")),
        ["Padrão", "empresa", "work"]
    );
}

#[test]
fn a_computer_that_never_ran_claude_has_only_the_usual_account() {
    let home = home(&[]);
    assert_eq!(names(home.path(), &home.path().join(".claude")), ["Padrão"]);
}
