use super::{shown, summary};
use crate::local_git::{ConflictBlock, FileConflict};

#[test]
fn long_sides_are_cut_and_empty_ones_explained() {
    assert_eq!(shown(""), ["(apagou este trecho)"]);
    assert_eq!(shown("a\r\n\r\n\tb\r\n"), ["a", " ", "    b"]);
    let long = "x\n".repeat(10);
    let lines = shown(&long);
    assert_eq!(lines.len(), 9);
    assert_eq!(lines[8], "… mais 2 linhas");
}

#[test]
fn summarizes_what_is_left() {
    let block = ConflictBlock {
        line: 1,
        ours_name: String::new(),
        theirs_name: String::new(),
        ours: String::new(),
        theirs: String::new(),
    };
    for (blocks, text) in [
        (None, "arquivo inteiro"),
        (Some(vec![]), "resolvido"),
        (Some(vec![block.clone()]), "1 bloco"),
        (Some(vec![block.clone(), block]), "2 blocos"),
    ] {
        let conflict = FileConflict {
            path: "a".to_owned(),
            blocks,
        };
        assert_eq!(summary(&conflict), text);
    }
}
