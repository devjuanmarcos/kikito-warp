//! Right-click menus of an environment's card and of its services.

use kikito_environments::{Service, ServiceKind};
use warp_core::ui::Icon;

use super::super::context_menu::MenuItem;
use super::run::{Overall, Phase};
use super::{EnvironmentKey, EnvironmentsAction};

fn item(
    label: &'static str,
    icon: Icon,
    action: EnvironmentsAction,
) -> MenuItem<EnvironmentsAction> {
    MenuItem {
        label: label.into(),
        icon,
        action,
        danger: false,
        separator_before: false,
        checked: false,
    }
}

pub(super) fn environment_items(
    key: &EnvironmentKey,
    overall: Overall,
    has_logs: bool,
) -> Vec<MenuItem<EnvironmentsAction>> {
    let toggle = match overall {
        Overall::Stopped => item(
            "Iniciar",
            Icon::Play,
            EnvironmentsAction::Start(key.clone()),
        ),
        Overall::Starting { .. } => item(
            "Cancelar",
            Icon::Stop,
            EnvironmentsAction::Stop(key.clone()),
        ),
        Overall::Running { .. } | Overall::Attention => {
            item("Parar", Icon::Stop, EnvironmentsAction::Stop(key.clone()))
        }
    };
    let mut items = vec![toggle];
    if has_logs {
        items.push(item(
            "Logs juntos",
            Icon::Terminal,
            EnvironmentsAction::ShowLogs(key.clone()),
        ));
    }
    items.push(item(
        "Editar",
        Icon::Pencil,
        EnvironmentsAction::Edit(key.clone()),
    ));
    items
}

/// What can be done now with a service; a single action isn't worth a menu, so it gives none.
pub(super) fn service_items(
    key: &EnvironmentKey,
    service: &Service,
    phase: Option<&Phase>,
    address: Option<String>,
    has_port: bool,
) -> Vec<MenuItem<EnvironmentsAction>> {
    let mut items = Vec::new();
    if let Some(label) = phase.and_then(run_again_label) {
        items.push(item(
            label,
            Icon::Refresh,
            EnvironmentsAction::Retry(key.clone(), service.name.clone()),
        ));
    }
    if phase.is_some_and(Phase::can_stop) && service.runs_as() != ServiceKind::Preparation {
        items.push(item(
            "Parar",
            Icon::Stop,
            EnvironmentsAction::StopService(key.clone(), service.name.clone()),
        ));
    }
    if let Some(address) = address {
        items.push(item(
            "Abrir no navegador",
            Icon::Globe,
            EnvironmentsAction::OpenAddress(address),
        ));
    }
    if has_port {
        items.push(item(
            "Mudar porta…",
            Icon::Pencil,
            EnvironmentsAction::EditPort(key.clone(), service.name.clone()),
        ));
    }
    if items.len() < 2 {
        items.clear();
    }
    items
}

/// How to call running the service again, when that makes sense in `phase`.
pub(super) fn run_again_label(phase: &Phase) -> Option<&'static str> {
    match phase {
        Phase::Waiting | Phase::Checking | Phase::External { .. } => None,
        Phase::Starting | Phase::Ready => Some("Reiniciar"),
        Phase::Restarting { .. } => Some("Reiniciar já"),
        Phase::Busy { .. } | Phase::DockerClosed | Phase::Failed { .. } => Some("Tentar de novo"),
        Phase::ContainerStopped { .. } => Some("Ligar de novo"),
        Phase::Stopped => Some("Iniciar serviço"),
    }
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
