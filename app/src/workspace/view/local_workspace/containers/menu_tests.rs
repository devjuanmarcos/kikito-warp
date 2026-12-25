use super::*;
use crate::containers::{Association, ContainerState, ContainerSummary};

fn row(state: ContainerState, project: Option<u64>) -> ContainerRow {
    ContainerRow {
        container: ContainerSummary {
            id: "abc".to_owned(),
            name: "banco".to_owned(),
            image: "postgres:16".to_owned(),
            state,
            status: String::new(),
            ports: Vec::new(),
            compose_project: None,
            compose_working_dir: None,
            compose_service: None,
            kikito_project: None,
        },
        project: project.map(|project| (project, Association::Compose)),
    }
}

fn project() -> ProjectRef {
    ProjectRef {
        id: 1,
        name: "Loja".to_owned(),
        path_key: "d:/loja".to_owned(),
    }
}

fn labels(items: &[MenuItem<ContainersAction>]) -> Vec<&str> {
    items.iter().map(|item| item.label.as_ref()).collect()
}

#[test]
fn running_container_can_be_stopped_and_entered() {
    let items = items(
        &row(ContainerState::Running, Some(1)),
        Some(&project()),
        false,
    );
    assert_eq!(
        labels(&items),
        [
            "Abrir detalhe",
            "Abrir sh no terminal",
            "Parar",
            "Reiniciar",
            "Copiar nome",
            "Tirar do projeto",
            "Remover…",
        ]
    );
}

#[test]
fn stopped_container_without_project_can_be_started_and_linked() {
    let items = items(&row(ContainerState::Exited, None), Some(&project()), false);
    assert_eq!(
        labels(&items),
        [
            "Abrir detalhe",
            "Iniciar",
            "Copiar nome",
            "Vincular a Loja",
            "Remover…",
        ]
    );
}

#[test]
fn container_of_another_project_is_not_linked_or_unlinked() {
    let items = items(
        &row(ContainerState::Exited, Some(2)),
        Some(&project()),
        false,
    );
    assert_eq!(
        labels(&items),
        ["Abrir detalhe", "Iniciar", "Copiar nome", "Remover…"]
    );
}

#[test]
fn removing_is_the_last_item_in_red_and_asks_first() {
    let items = items(&row(ContainerState::Running, None), None, false);
    let (last, others) = items.split_last().unwrap();
    assert!(last.danger && last.separator_before);
    assert_eq!(
        last.action,
        ContainersAction::RequestRemove("abc".to_owned())
    );
    assert!(others.iter().all(|item| !item.danger));
}

#[test]
fn a_container_being_changed_offers_no_other_change() {
    let items = items(&row(ContainerState::Running, None), None, true);
    assert_eq!(
        labels(&items),
        ["Abrir detalhe", "Abrir sh no terminal", "Copiar nome"]
    );
}
