//! Right-click menu of a container's card.

use warp_core::ui::Icon;

use super::super::context_menu::MenuItem;
use super::ContainersAction;
use crate::containers::docker::ContainerAction;
use crate::containers::{ContainerRow, ProjectRef};

/// `pending` is whether an action is running on the container, which hides the ones that change it.
pub(super) fn items(
    row: &ContainerRow,
    selected: Option<&ProjectRef>,
    pending: bool,
) -> Vec<MenuItem<ContainersAction>> {
    let container = &row.container;
    let id = &container.id;
    let item = |label: String, icon, action| MenuItem {
        label: label.into(),
        icon,
        action,
        danger: false,
        separator_before: false,
        checked: false,
    };
    let apply = |label: &str, icon, action| {
        item(
            label.to_owned(),
            icon,
            ContainersAction::Apply {
                action,
                id: id.clone(),
            },
        )
    };
    let active = container.state.is_active();
    let mut items = vec![item(
        "Abrir detalhe".to_owned(),
        Icon::Maximize,
        ContainersAction::OpenDetail(id.clone()),
    )];
    if active {
        items.push(item(
            "Abrir sh no terminal".to_owned(),
            Icon::Terminal,
            ContainersAction::OpenShell(container.name.clone()),
        ));
    }
    if !pending {
        if active {
            items.push(MenuItem {
                separator_before: true,
                ..apply("Parar", Icon::Stop, ContainerAction::Stop)
            });
            items.push(apply("Reiniciar", Icon::Refresh, ContainerAction::Restart));
        } else {
            items.push(MenuItem {
                separator_before: true,
                ..apply("Iniciar", Icon::Play, ContainerAction::Start)
            });
        }
    }
    items.push(MenuItem {
        separator_before: true,
        ..item(
            "Copiar nome".to_owned(),
            Icon::Copy,
            ContainersAction::Copy(container.name.clone()),
        )
    });
    if let Some(project) = selected {
        if row.project_id() == Some(project.id) {
            items.push(item(
                "Tirar do projeto".to_owned(),
                Icon::X,
                ContainersAction::Unlink(id.clone()),
            ));
        } else if row.project.is_none() {
            items.push(item(
                format!("Vincular a {}", project.name),
                Icon::Plus,
                ContainersAction::Link(id.clone()),
            ));
        }
    }
    if !pending {
        items.push(MenuItem {
            danger: true,
            separator_before: true,
            ..item(
                "Remover…".to_owned(),
                Icon::Trash,
                ContainersAction::RequestRemove(id.clone()),
            )
        });
    }
    items
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
