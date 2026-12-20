use std::sync::mpsc::{Receiver, sync_channel};

use project_browser::{BrowserModel, BrowserSessionId, ProjectId, SessionOwner};
use warpui::{App, ModelHandle};

use super::*;
use crate::local_workspace::model::WorkspaceModel;
use crate::persistence::ModelEvent;

const ACTIONS: [BrowserNavigationAction; 4] = [
    BrowserNavigationAction::Back,
    BrowserNavigationAction::Forward,
    BrowserNavigationAction::Reload,
    BrowserNavigationAction::Stop,
];

fn fixture(
    app: &mut App,
) -> (
    ModelHandle<BrowserCoordinator>,
    Receiver<ModelEvent>,
    BrowserSessionId,
    BrowserTabId,
) {
    let workspace = app.add_model(|_| {
        let mut model = WorkspaceModel::default();
        let organization = model.add_organization("test").unwrap();
        model
            .add_project(organization, "project", r"C:\project")
            .unwrap();
        model
    });
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    let tab = model.open_tab(session, "https://saved.example/").unwrap();
    let (writer, receiver) = sync_channel(4);
    let coordinator =
        app.add_model(|_| BrowserCoordinator::restore(Some(Ok(model.snapshot())), Some(writer)));
    coordinator.update(app, |coordinator, ctx| {
        coordinator.observe_workspace(workspace, ctx)
    });
    (coordinator, receiver, session, tab)
}

#[test]
fn unavailable_controller_does_not_revoke_an_agent_or_change_saved_metadata() {
    App::test((), |mut app| async move {
        for action in ACTIONS {
            let (coordinator, receiver, session, tab) = fixture(&mut app);
            coordinator.update(&mut app, |coordinator, ctx| {
                let before = coordinator.model().unwrap().snapshot();
                let lease = coordinator
                    .state
                    .as_mut()
                    .unwrap()
                    .acquire(session, tab)
                    .unwrap();
                assert_eq!(
                    coordinator.control_project_navigation_as_user(tab, action, ctx),
                    Err("Browser controller is unavailable".into())
                );
                assert!(coordinator.model().unwrap().authorize(lease).is_ok());
                assert_eq!(coordinator.model().unwrap().snapshot(), before);
            });
            assert!(receiver.try_recv().is_err());
        }
    });
}

#[test]
fn pending_metadata_prevents_navigation_controls_before_agent_revocation() {
    App::test((), |mut app| async move {
        let (coordinator, receiver, session, tab) = fixture(&mut app);
        let pending = coordinator.update(&mut app, |coordinator, ctx| {
            let lease = coordinator
                .state
                .as_mut()
                .unwrap()
                .acquire(session, tab)
                .unwrap();
            let pending = coordinator.select_project_tab(tab, ctx).unwrap();
            for action in ACTIONS {
                assert!(
                    coordinator
                        .control_project_navigation_as_user(tab, action, ctx)
                        .is_err()
                );
                assert!(coordinator.model().unwrap().authorize(lease).is_ok());
            }
            pending
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = receiver.try_recv().unwrap() else {
            panic!("expected metadata write")
        };
        response.send(Ok(())).unwrap();
        pending.wait().await.unwrap();
        assert!(receiver.try_recv().is_err());
    });
}

#[test]
fn human_controls_revoke_new_agent_work_and_preserve_issued_commands_until_completion() {
    App::test((), |mut app| async move {
        for action in ACTIONS {
            let (coordinator, receiver, session, tab) = fixture(&mut app);
            coordinator.update(&mut app, |coordinator, ctx| {
                let model = coordinator.state.as_mut().unwrap();
                let ticket = model.prepare_runtime(tab).unwrap();
                let binding = model.bind_runtime(ticket, "native-test").unwrap();
                let lease = model.acquire(session, tab).unwrap();
                let command = model.begin_runtime_command(lease, &binding).unwrap();
                let before = model.snapshot();
                assert!(
                    coordinator
                        .control_project_navigation_as_user(tab, action, ctx)
                        .is_err()
                );
                assert!(coordinator.model().unwrap().authorize(lease).is_err());
                assert!(!coordinator.model().unwrap().runtime_is_drained(tab));
                assert!(coordinator.finish_native_command(command, ctx));
                assert!(
                    coordinator
                        .model()
                        .unwrap()
                        .authorize_human_input(&binding)
                        .is_ok()
                );
                assert_eq!(coordinator.model().unwrap().snapshot(), before);
                assert_eq!(
                    coordinator.control_project_navigation_as_user(tab, action, ctx),
                    Err("Browser controller is unavailable".into())
                );
            });
            assert!(receiver.try_recv().is_err());
        }
    });
}
