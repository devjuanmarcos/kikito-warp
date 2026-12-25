use std::sync::mpsc::{Receiver, sync_channel};

use project_browser::{BrowserModel, BrowserSessionId};
use warpui::{App, ModelHandle, WindowId};

use super::*;
use crate::local_workspace::model::WorkspaceModel;
use crate::persistence::ModelEvent;

struct Fixture {
    coordinator: ModelHandle<BrowserCoordinator>,
    workspace: ModelHandle<WorkspaceModel>,
    receiver: Receiver<ModelEvent>,
    session: BrowserSessionId,
    first: BrowserTabId,
    second: BrowserTabId,
}

fn fixture(app: &mut App) -> Fixture {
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
    let first = model.open_tab(session, "https://first.example/").unwrap();
    let second = model.open_tab(session, "https://second.example/").unwrap();
    let (sender, receiver) = sync_channel(4);
    let coordinator =
        app.add_model(|_| BrowserCoordinator::restore(Some(Ok(model.snapshot())), Some(sender)));
    coordinator.update(app, |coordinator, ctx| {
        coordinator.observe_workspace(workspace.clone(), ctx)
    });
    Fixture {
        coordinator,
        workspace,
        receiver,
        session,
        first,
        second,
    }
}

#[test]
fn selection_navigation_and_close_publish_only_after_successful_persistence() {
    App::test((), |mut app| async move {
        for operation in [
            TabMutation::Select,
            TabMutation::navigate("https://new.example/").unwrap(),
            TabMutation::Close,
            TabMutation::Pin(true),
        ] {
            for saved in [Ok(()), Err("disk full".to_owned())] {
                let f = fixture(&mut app);
                let before = f.coordinator.read(&app, |coordinator, _| {
                    coordinator.model().unwrap().snapshot()
                });
                let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
                    let pending = match &operation {
                        TabMutation::Select => coordinator.select_project_tab(f.second, ctx),
                        TabMutation::Navigate(url) => {
                            coordinator.navigate_project_tab(f.first, url.as_str(), ctx)
                        }
                        TabMutation::Close => coordinator.close_project_tab(f.first, ctx),
                        TabMutation::Pin(pinned) => {
                            coordinator.pin_project_tab(f.second, *pinned, ctx)
                        }
                    }
                    .unwrap();
                    assert!(coordinator.is_saving_metadata());
                    assert!(!coordinator.is_creating_tab());
                    assert_eq!(coordinator.model().unwrap().snapshot(), before);
                    assert!(
                        coordinator
                            .return_tab_control(pending.tab_id(), ctx)
                            .is_err()
                    );
                    assert!(futures::executor::block_on(coordinator.persist_current()).is_err());
                    pending
                });
                let tab = pending.tab_id();
                let ModelEvent::SaveProjectBrowser { snapshot, response } =
                    f.receiver.try_recv().unwrap()
                else {
                    panic!("expected browser write")
                };
                match &operation {
                    TabMutation::Select => {
                        assert_eq!(snapshot.sessions[0].selected_tab, Some(f.second))
                    }
                    TabMutation::Navigate(..) => assert_eq!(
                        snapshot.sessions[0].tabs[0].url.as_str(),
                        "https://new.example/"
                    ),
                    TabMutation::Close => {
                        assert_eq!(snapshot.sessions[0].tabs.len(), 1);
                        assert_eq!(snapshot.sessions[0].tabs[0].id, f.second);
                        assert_eq!(snapshot.sessions[0].selected_tab, Some(f.second));
                    }
                    TabMutation::Pin(pinned) => {
                        assert_eq!(snapshot.sessions[0].tabs[0].id, f.second);
                        assert_eq!(snapshot.sessions[0].tabs[0].pinned, *pinned);
                    }
                }
                response.send(saved.clone()).unwrap();
                assert_eq!(pending.wait().await, saved.clone().map(|()| tab));
                f.coordinator.read(&app, |coordinator, _| {
                    assert!(!coordinator.is_saving_metadata());
                    assert_eq!(
                        coordinator.metadata_error(),
                        saved.as_ref().err().map(String::as_str)
                    );
                    assert_eq!(
                        coordinator.model().unwrap().snapshot(),
                        if saved.is_ok() { snapshot } else { before }
                    );
                });
            }
        }
    });
}

#[test]
fn a_muted_tab_is_forgotten_once_it_closes() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.set_tab_muted(f.first, true, ctx).unwrap();
            coordinator.set_tab_muted(f.second, true, ctx).unwrap();
            coordinator.set_tab_muted(f.second, false, ctx).unwrap();
            assert!(coordinator.is_tab_muted(f.first));
            assert!(!coordinator.is_tab_muted(f.second));
            coordinator.close_project_tab(f.first, ctx).unwrap()
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = f.receiver.try_recv().unwrap() else {
            panic!("expected browser write")
        };
        response.send(Ok(())).unwrap();
        pending.wait().await.unwrap();
        f.coordinator.read(&app, |coordinator, _| {
            assert!(!coordinator.is_tab_muted(f.first));
        });
    });
}

#[test]
fn invalid_navigation_does_not_revoke_agent_control_or_enqueue_a_write() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        f.coordinator.update(&mut app, |coordinator, ctx| {
            let lease = coordinator
                .state
                .as_mut()
                .unwrap()
                .acquire(f.session, f.first)
                .unwrap();
            assert!(
                coordinator
                    .navigate_project_tab(f.first, "javascript:alert(1)", ctx)
                    .is_err()
            );
            assert!(coordinator.model().unwrap().authorize(lease).is_ok());
            assert!(!coordinator.is_saving_metadata());
        });
        assert!(f.receiver.try_recv().is_err());
    });
}

#[test]
fn deleted_project_cannot_publish_a_pending_edit() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.select_project_tab(f.second, ctx).unwrap()
        });
        f.workspace.update(&mut app, |workspace, ctx| {
            workspace.remove_project(1).unwrap();
            ctx.notify();
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = f.receiver.try_recv().unwrap() else {
            panic!("expected browser write")
        };
        response.send(Ok(())).unwrap();
        assert!(pending.wait().await.is_err());
        f.coordinator.read(&app, |coordinator, _| {
            assert!(coordinator.model().unwrap().snapshot().sessions.is_empty())
        });
    });
}

#[test]
fn navigation_revoke_waits_for_issued_work_and_close_preserves_its_drain_token() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        let command = f.coordinator.update(&mut app, |coordinator, ctx| {
            let model = coordinator.state.as_mut().unwrap();
            let ticket = model.prepare_runtime(f.first).unwrap();
            let binding = model.bind_runtime(ticket, "native-first").unwrap();
            let lease = model.acquire(f.session, f.first).unwrap();
            let command = model.begin_runtime_command(lease, &binding).unwrap();
            assert!(
                coordinator
                    .navigate_project_tab(f.first, "https://new.example/", ctx)
                    .is_err()
            );
            assert!(coordinator.model().unwrap().authorize(lease).is_err());
            command
        });
        assert!(f.receiver.try_recv().is_err());
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.close_project_tab(f.first, ctx).unwrap()
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = f.receiver.try_recv().unwrap() else {
            panic!("expected browser write")
        };
        response.send(Ok(())).unwrap();
        pending.wait().await.unwrap();
        f.coordinator.update(&mut app, |coordinator, ctx| {
            assert!(coordinator.model().unwrap().tab_context(f.first).is_err());
            assert!(!coordinator.model().unwrap().runtime_is_drained(f.first));
            assert!(coordinator.finish_native_command(command, ctx));
            assert!(coordinator.model().unwrap().runtime_is_drained(f.first));
        });
    });
}

#[test]
fn cancelled_initialization_still_blocks_a_second_native_controller_until_completion() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        f.coordinator.update(&mut app, |coordinator, ctx| {
            let ticket = coordinator
                .state
                .as_mut()
                .unwrap()
                .prepare_runtime(f.first)
                .unwrap();
            let task = ctx
                .foreground_executor()
                .spawn(std::future::pending::<()>());
            coordinator.native.pending.insert(ticket, task);
            assert!(coordinator.cancel_native_page(ticket, ctx));
            let error = coordinator
                .request_native_page(
                    f.first,
                    WindowId::new(),
                    warpui::geometry::rect::RectF::default(),
                    ctx,
                )
                .unwrap_err();
            assert_eq!(
                error,
                "Browser metadata or controller creation is still pending"
            );
            assert_eq!(coordinator.native.pending.len(), 1);
            assert!(coordinator.native.cancelled.contains(&ticket));
            assert!(coordinator.native.runtime.is_none());
        });
    });
}

#[test]
fn missing_controller_reports_dispatch_failure_and_keeps_the_saved_navigation_intent() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            let model = coordinator.state.as_mut().unwrap();
            let ticket = model.prepare_runtime(f.first).unwrap();
            model.bind_runtime(ticket, "lost-controller").unwrap();
            coordinator
                .navigate_project_tab(f.first, "https://new.example/", ctx)
                .unwrap()
        });
        let ModelEvent::SaveProjectBrowser { snapshot, response } = f.receiver.try_recv().unwrap()
        else {
            panic!("expected browser write")
        };
        response.send(Ok(())).unwrap();
        assert_eq!(
            pending.wait().await.unwrap_err(),
            "Browser controller is unavailable; the navigation intent was saved"
        );
        f.coordinator.read(&app, |coordinator, _| {
            assert_eq!(coordinator.model().unwrap().snapshot(), snapshot);
            assert!(
                coordinator
                    .model()
                    .unwrap()
                    .runtime_binding(f.first)
                    .is_none()
            );
            assert!(coordinator.metadata_error().is_some());
        });
    });
}

#[test]
fn extension_panels_are_open_but_never_saved() {
    App::test((), |mut app| async move {
        let f = fixture(&mut app);
        let owner = SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        };
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.open_panel_tab(owner, f.first, ctx).unwrap()
        });
        let panel = pending.tab_id();
        let saved_tabs = || {
            let ModelEvent::SaveProjectBrowser { snapshot, response } =
                f.receiver.try_recv().unwrap()
            else {
                panic!("expected browser write")
            };
            response.send(Ok(())).unwrap();
            let session = &snapshot.sessions[0];
            (
                session.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
                session.selected_tab,
            )
        };
        assert_eq!(saved_tabs().0, [f.first, f.second]);
        pending.wait().await.unwrap();
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            assert!(coordinator.model().unwrap().tab_context(panel).is_ok());
            coordinator.select_project_tab(panel, ctx).unwrap()
        });
        assert_eq!(saved_tabs(), (vec![f.first, f.second], Some(f.first)));
        pending.wait().await.unwrap();
        let pending = f.coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.close_project_tab(panel, ctx).unwrap()
        });
        saved_tabs();
        pending.wait().await.unwrap();
        f.coordinator.read(&app, |coordinator, _| {
            assert!(coordinator.native.panels.is_empty());
        });
    });
}
