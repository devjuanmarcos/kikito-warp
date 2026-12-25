use chrono::Local;
use kikito_copies::{Comparison, NewCommit};

use super::{Step, step, tags, title};

fn ready() -> Comparison {
    Comparison {
        folder: "C:/copias/tarefa".into(),
        branch: Some("tarefa".to_owned()),
        target: Some("main".to_owned()),
        target_commit: "a".repeat(40),
        base: "b".repeat(40),
        head: "c".repeat(40),
        snapshot: "c".repeat(40),
        files: Vec::new(),
        commits: vec![NewCommit {
            subject: "feat: novo".to_owned(),
            time: Local::now(),
        }],
        uncommitted: 0,
        conflicts: Some(Vec::new()),
        unresolved: None,
    }
}

fn texts(comparison: &Comparison) -> Vec<String> {
    tags(comparison).into_iter().map(|(text, _)| text).collect()
}

#[test]
fn offers_one_step_at_a_time() {
    let comparison = ready();
    assert_eq!(step(&comparison), Step::Join);
    assert_eq!(title(&comparison), "tarefa e main");
    let conflicting = Comparison {
        conflicts: Some(vec!["a.txt".to_owned()]),
        ..ready()
    };
    assert_eq!(step(&conflicting), Step::BringTarget);
    let pending = Comparison {
        uncommitted: 2,
        ..conflicting
    };
    assert_eq!(step(&pending), Step::Commit);
    let merging = Comparison {
        unresolved: Some(Vec::new()),
        ..pending
    };
    assert_eq!(step(&merging), Step::Resolve);
    let equal = Comparison {
        commits: Vec::new(),
        ..ready()
    };
    assert_eq!(step(&equal), Step::Nothing);
    assert!(tags(&equal).is_empty());
}

#[test]
fn tells_if_the_join_has_conflicts() {
    assert_eq!(texts(&ready()), ["1 commit", "Junta sem conflito"]);
    let conflicting = Comparison {
        conflicts: Some(vec!["a.txt".to_owned(), "b.txt".to_owned()]),
        ..ready()
    };
    assert_eq!(texts(&conflicting), ["1 commit", "2 arquivos com conflito"]);
    let unknown = Comparison {
        conflicts: None,
        ..ready()
    };
    assert_eq!(texts(&unknown), ["1 commit"]);
}
