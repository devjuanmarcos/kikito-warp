use std::path::{Path, PathBuf};

use kikito_copies::{CopyState, Inspection, WorkingCopy};

use super::{can_clean, clean_question, lacks, lost_warning, rest_of_files, short_path, tags_of};

fn copy(changed: usize, ahead: usize) -> WorkingCopy {
    WorkingCopy {
        folder: PathBuf::from("/copias/tarefa"),
        branch: Some("tarefa".to_owned()),
        main: false,
        locked: None,
        missing: false,
        lacking: Vec::new(),
        state: Ok(CopyState {
            changed,
            ahead: Some(ahead),
            last_activity: None,
        }),
    }
}

fn texts(copy: &WorkingCopy) -> Vec<String> {
    tags_of(copy, Some("main"), false)
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn the_tags_tell_what_a_copy_still_holds() {
    assert_eq!(texts(&copy(0, 0)), ["Tudo em commit", "Nada fora de main"]);
    assert_eq!(
        texts(&copy(2, 1)),
        ["2 arquivos sem commit", "1 commit fora de main"]
    );
    let missing = WorkingCopy {
        missing: true,
        ..copy(0, 0)
    };
    assert_eq!(texts(&missing), ["Pasta não encontrada"]);
}

#[test]
fn only_a_free_copy_can_be_cleaned() {
    let project = Some(Path::new("/projeto"));
    assert!(can_clean(project, &copy(3, 3), false));
    assert!(!can_clean(project, &copy(0, 0), true));
    assert!(!can_clean(
        Some(Path::new("/copias/tarefa/app")),
        &copy(0, 0),
        false
    ));
    let locked = WorkingCopy {
        locked: Some(String::new()),
        ..copy(0, 0)
    };
    assert!(!can_clean(project, &locked, false));
    let main = WorkingCopy {
        main: true,
        ..copy(0, 0)
    };
    assert!(!can_clean(project, &main, false));
}

#[test]
fn the_question_tells_what_comes_back_and_what_does_not() {
    let inspection = |changed| Inspection {
        changed,
        lost: Vec::new(),
    };
    assert!(!clean_question(&inspection(0)).contains("guardado"));
    assert!(clean_question(&inspection(4)).contains("Os 4 arquivos"));
    let lost: Vec<String> = (1..=7).map(|number| format!("{number}.env")).collect();
    assert!(lost_warning(&lost).contains("5.env e mais 2."));
}

#[test]
fn a_copy_tells_what_it_lacks() {
    let env = [".env".to_owned()];
    let two = [".env".to_owned(), "app/.env".to_owned()];
    assert_eq!(lacks(&[], false), None);
    assert_eq!(lacks(&[], true).as_deref(), Some("Faltam dependências"));
    assert_eq!(
        lacks(&env, true).as_deref(),
        Some("Falta .env e dependências")
    );
    assert_eq!(lacks(&two, false).as_deref(), Some("Faltam 2 arquivos"));
}

#[test]
fn files_out_of_the_list_are_counted() {
    let files = |coming, others| {
        rest_of_files(std::iter::repeat_n(true, coming).chain(std::iter::repeat_n(false, others)))
    };
    assert_eq!(files(3, 7), None);
    assert_eq!(files(3, 9).as_deref(), Some("e mais 2 que ficam de fora"));
    assert_eq!(files(12, 0).as_deref(), Some("e mais 2 que vão junto"));
}

#[test]
fn shows_the_end_of_long_paths() {
    assert_eq!(
        short_path(Path::new("D:\\um\\dois\\projetos\\loja\\copia")),
        "…/projetos/loja/copia"
    );
    assert_eq!(short_path(Path::new("D:/loja")), "D:/loja");
}
