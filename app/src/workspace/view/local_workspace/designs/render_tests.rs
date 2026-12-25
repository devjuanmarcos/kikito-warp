use super::*;

fn design(kind: DesignKind) -> Design {
    Design::new("https://claude.ai/artifact/abc", "Tela", kind, None).unwrap()
}

fn labels(design: &Design, linked_here: bool, has_project: bool) -> Vec<String> {
    card_menu_items(design, linked_here, has_project)
        .into_iter()
        .map(|item| item.label.into_owned())
        .collect()
}

#[test]
fn a_linked_card_can_be_renamed_and_unlinked() {
    let labels = labels(&design(DesignKind::Page), true, true);
    assert!(labels.contains(&"Renomear".to_owned()));
    assert!(labels.contains(&"Tirar do projeto".to_owned()));
    assert!(!labels.contains(&"Trazer para este projeto".to_owned()));
    assert!(!labels.contains(&"Tornar principal".to_owned()));
}

#[test]
fn only_a_secondary_design_system_can_become_the_main_one() {
    let main = "Tornar principal".to_owned();
    let mut system = design(DesignKind::DesignSystem);
    assert!(labels(&system, true, true).contains(&main));
    assert!(!labels(&system, false, true).contains(&main));
    system.main = true;
    assert!(!labels(&system, true, true).contains(&main));
}

#[test]
fn an_unlinked_card_is_only_brought_in_when_a_project_is_open() {
    let bring = "Trazer para este projeto".to_owned();
    let page = design(DesignKind::Page);
    assert!(labels(&page, false, true).contains(&bring));
    assert_eq!(labels(&page, false, false).len(), 4);
}
