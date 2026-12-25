use project_browser::{BrowserModel, SessionOwner};
use warpui::App;

use super::*;
use crate::persistence::ModelEvent;

#[test]
fn new_tabs_are_published_only_after_successful_persistence() {
    App::test((), |mut app| async move {
        for saved in [Ok(()), Err("disk full".to_owned())] {
            let workspace = app.add_model(|_| {
                let mut model = WorkspaceModel::default();
                let organization = model.add_organization("test").unwrap();
                model
                    .add_project(organization, "first", r"C:\first")
                    .unwrap();
                model
            });
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let coordinator = app.add_model(|_| {
                BrowserCoordinator::restore(
                    Some(Ok(BrowserModel::default().snapshot())),
                    Some(sender),
                )
            });
            let owner = SessionOwner {
                project_id: ProjectId::new(1).unwrap(),
                terminal_session_id: None,
            };
            let pending = coordinator.update(&mut app, |coordinator, ctx| {
                coordinator.observe_workspace(workspace, ctx);
                let pending = coordinator
                    .open_project_tab(owner, "https://example.com/", ctx)
                    .unwrap();
                assert!(coordinator.is_creating_tab());
                assert!(
                    coordinator
                        .model()
                        .unwrap()
                        .tab_context(pending.tab_id())
                        .is_err()
                );
                assert!(
                    coordinator
                        .open_project_tab(owner, "about:blank", ctx)
                        .is_err()
                );
                assert!(!coordinator.can_save());
                assert!(futures::executor::block_on(coordinator.persist_current()).is_err());
                pending
            });
            let tab = pending.tab_id();
            let ModelEvent::SaveProjectBrowser { snapshot, response } =
                receiver.try_recv().unwrap()
            else {
                panic!("expected browser snapshot")
            };
            assert_eq!(snapshot.sessions[0].tabs[0].id, tab);
            response.send(saved.clone()).unwrap();
            let result = pending.wait().await;
            assert_eq!(result, saved.clone().map(|()| tab));
            coordinator.read(&app, |coordinator, _| {
                assert!(!coordinator.is_creating_tab());
                assert_eq!(
                    coordinator.model().unwrap().tab_context(tab).is_ok(),
                    saved.is_ok()
                );
                assert_eq!(
                    coordinator.tab_creation_error(),
                    saved.as_ref().err().map(String::as_str)
                );
            });
        }
    });
}

#[test]
fn unavailable_projects_and_persistence_do_not_publish_tabs() {
    App::test((), |mut app| async move {
        let workspace = app.add_model(|_| {
            let mut model = WorkspaceModel::default();
            let organization = model.add_organization("test").unwrap();
            model
                .add_project(organization, "first", r"C:\first")
                .unwrap();
            model
        });
        let coordinator = app.add_model(|_| {
            BrowserCoordinator::restore(Some(Ok(BrowserModel::default().snapshot())), None)
        });
        coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.observe_workspace(workspace, ctx);
            for id in [1, 99] {
                assert!(
                    coordinator
                        .open_project_tab(
                            SessionOwner {
                                project_id: ProjectId::new(id).unwrap(),
                                terminal_session_id: None
                            },
                            "about:blank",
                            ctx
                        )
                        .is_err()
                );
            }
            assert!(!coordinator.is_creating_tab());
            assert!(coordinator.model().unwrap().snapshot().sessions.is_empty());
        });
    });
}

#[test]
fn deleting_another_project_during_save_preserves_the_new_tab() {
    App::test((), |mut app| async move {
        let workspace = app.add_model(|_| {
            let mut model = WorkspaceModel::default();
            let organization = model.add_organization("test").unwrap();
            model
                .add_project(organization, "first", r"C:\first")
                .unwrap();
            model
                .add_project(organization, "second", r"C:\second")
                .unwrap();
            model
        });
        let owner = SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        };
        let mut restored = BrowserModel::default();
        let other = restored
            .ensure_session(SessionOwner {
                project_id: ProjectId::new(2).unwrap(),
                ..owner
            })
            .unwrap();
        restored.open_tab(other, "about:blank").unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let coordinator = app.add_model(|_| {
            BrowserCoordinator::restore(Some(Ok(restored.snapshot())), Some(sender))
        });
        let pending = coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.observe_workspace(workspace.clone(), ctx);
            coordinator
                .open_project_tab(owner, "https://new.example/", ctx)
                .unwrap()
        });
        let tab = pending.tab_id();
        workspace.update(&mut app, |model, ctx| {
            model.remove_project(2).unwrap();
            ctx.notify();
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = receiver.try_recv().unwrap() else {
            panic!("expected browser snapshot")
        };
        response.send(Ok(())).unwrap();
        assert_eq!(pending.wait().await.unwrap(), tab);
        coordinator.read(&app, |coordinator, _| {
            let snapshot = coordinator.model().unwrap().snapshot();
            assert_eq!(snapshot.sessions.len(), 1);
            assert_eq!(snapshot.sessions[0].owner, owner);
            assert_eq!(snapshot.sessions[0].tabs[0].id, tab);
        });
    });
}

#[test]
fn project_deleted_while_saving_cannot_publish_a_new_tab() {
    App::test((), |mut app| async move {
        let workspace = app.add_model(|_| {
            let mut model = WorkspaceModel::default();
            let organization = model.add_organization("test").unwrap();
            model
                .add_project(organization, "first", r"C:\first")
                .unwrap();
            model
        });
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let coordinator = app.add_model(|_| {
            BrowserCoordinator::restore(Some(Ok(BrowserModel::default().snapshot())), Some(sender))
        });
        let pending = coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.observe_workspace(workspace.clone(), ctx);
            coordinator
                .open_project_tab(
                    SessionOwner {
                        project_id: ProjectId::new(1).unwrap(),
                        terminal_session_id: None,
                    },
                    "about:blank",
                    ctx,
                )
                .unwrap()
        });
        workspace.update(&mut app, |model, ctx| {
            model.remove_project(1).unwrap();
            ctx.notify();
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = receiver.try_recv().unwrap() else {
            panic!("expected browser snapshot")
        };
        response.send(Ok(())).unwrap();
        assert!(pending.wait().await.is_err());
        coordinator.read(&app, |coordinator, _| {
            assert!(coordinator.model().unwrap().snapshot().sessions.is_empty())
        });
    });
}

#[test]
fn project_removal_revokes_pending_creation_without_removing_other_projects() {
    App::test((), |mut app| async move {
        let workspace = app.add_model(|_| {
            let mut model = WorkspaceModel::default();
            let organization = model.add_organization("test").unwrap();
            assert_eq!(
                model
                    .add_project(organization, "first", r"C:\first")
                    .unwrap(),
                1
            );
            assert_eq!(
                model
                    .add_project(organization, "second", r"C:\second")
                    .unwrap(),
                2
            );
            model
        });
        let mut model = BrowserModel::default();
        let mut tabs = Vec::new();
        for id in [1, 2] {
            let session = model
                .ensure_session(SessionOwner {
                    project_id: ProjectId::new(id).unwrap(),
                    terminal_session_id: None,
                })
                .unwrap();
            tabs.push(model.open_tab(session, "about:blank").unwrap());
        }
        let ticket = model.prepare_runtime(tabs[0]).unwrap();
        let coordinator =
            app.add_model(|_| BrowserCoordinator::restore(Some(Ok(model.snapshot())), None));
        coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.state = Ok(model);
            coordinator.observe_workspace(workspace.clone(), ctx);
        });
        workspace.update(&mut app, |model, ctx| {
            model.remove_project(1).unwrap();
            ctx.notify();
        });
        coordinator.update(&mut app, |coordinator, _| {
            let model = coordinator.state.as_mut().unwrap();
            assert!(model.tab_context(tabs[0]).is_err());
            assert!(model.tab_context(tabs[1]).is_ok());
            assert!(model.bind_runtime(ticket, "late-native-target").is_err());
        });
    });
}

#[test]
fn failed_workspace_restore_preserves_browser_metadata_and_denies_native_creation() {
    App::test((), |mut app| async move {
        let workspace = app.add_model(|_| {
            let mut model = WorkspaceModel::default();
            model.set_status_error(Some("restore failed".into()));
            model
        });
        let mut model = BrowserModel::default();
        let session = model
            .ensure_session(SessionOwner {
                project_id: ProjectId::new(1).unwrap(),
                terminal_session_id: None,
            })
            .unwrap();
        let tab = model.open_tab(session, "https://example.com/").unwrap();
        let snapshot = model.snapshot();
        let coordinator =
            app.add_model(|_| BrowserCoordinator::restore(Some(Ok(snapshot.clone())), None));
        coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.observe_workspace(workspace, ctx);
            assert!(coordinator.project_is_live(tab, ctx).is_err());
            assert_eq!(coordinator.model().unwrap().snapshot(), snapshot);
            assert!(coordinator.native.runtime.is_none());
        });
    });
}

#[test]
fn a_process_that_keeps_dying_is_not_brought_back() {
    let now = Instant::now();
    assert!(may_recover(None, now));
    assert!(!may_recover(Some(now), now + Duration::from_secs(5)));
    assert!(may_recover(Some(now), now + CRASH_LOOP));
}
