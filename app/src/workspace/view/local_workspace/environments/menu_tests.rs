use super::*;

fn key() -> EnvironmentKey {
    EnvironmentKey {
        place: 1_u64.into(),
        name: "Dev".to_owned(),
    }
}

fn service() -> Service {
    Service {
        name: "API".to_owned(),
        ..Service::default()
    }
}

fn labels(items: &[MenuItem<EnvironmentsAction>]) -> Vec<&str> {
    items.iter().map(|item| item.label.as_ref()).collect()
}

#[test]
fn environment_menu_starts_cancels_or_stops_by_state() {
    let first = |overall| environment_items(&key(), overall, false).remove(0);
    assert_eq!(first(Overall::Stopped).label, "Iniciar");
    assert_eq!(
        first(Overall::Starting { ready: 0, total: 2 }).label,
        "Cancelar"
    );
    assert_eq!(first(Overall::Running { total: 2 }).label, "Parar");
    assert_eq!(first(Overall::Attention).label, "Parar");
}

#[test]
fn environment_menu_offers_the_logs_once_there_are_some() {
    let items = |has_logs| environment_items(&key(), Overall::Stopped, has_logs);
    assert_eq!(labels(&items(false)), ["Iniciar", "Editar"]);
    assert_eq!(labels(&items(true)), ["Iniciar", "Logs juntos", "Editar"]);
}

#[test]
fn service_menu_lists_only_what_can_be_done_now() {
    let address = Some("http://localhost:3000".to_owned());
    let ready = service_items(&key(), &service(), Some(&Phase::Ready), address, true);
    assert_eq!(
        labels(&ready),
        ["Reiniciar", "Parar", "Abrir no navegador", "Mudar porta…"]
    );

    let failed = Phase::Failed {
        message: "saiu com código 1".to_owned(),
        install: None,
    };
    let failed = service_items(&key(), &service(), Some(&failed), None, true);
    assert_eq!(labels(&failed), ["Tentar de novo", "Mudar porta…"]);

    let stopped = service_items(&key(), &service(), Some(&Phase::Stopped), None, true);
    assert_eq!(labels(&stopped), ["Iniciar serviço", "Mudar porta…"]);
}

fn external() -> Phase {
    Phase::External {
        program: "node.exe".to_owned(),
        pid: 1,
    }
}

#[test]
fn what_runs_outside_kikito_is_neither_restarted_nor_stopped() {
    let address = Some("http://localhost:3000".to_owned());
    let items = service_items(&key(), &service(), Some(&external()), address, true);
    assert_eq!(labels(&items), ["Abrir no navegador", "Mudar porta…"]);
}

#[test]
fn a_single_action_gives_no_service_menu() {
    assert!(service_items(&key(), &service(), None, None, true).is_empty());
}
