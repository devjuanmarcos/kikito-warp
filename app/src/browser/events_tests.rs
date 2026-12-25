use project_browser::{BrowserModel, BrowserSessionId, ProjectId, SessionOwner};
use warpui::{App, ModelHandle};

use super::*;
use crate::local_workspace::model::WorkspaceModel;
use crate::persistence::ModelEvent;

fn metadata_idle(
    app: &mut App,
    coordinator: &ModelHandle<BrowserCoordinator>,
) -> futures::channel::oneshot::Receiver<()> {
    let (sender, receiver) = futures::channel::oneshot::channel();
    if coordinator.read(app, |coordinator, _| !coordinator.is_saving_metadata()) {
        sender.send(()).unwrap();
    } else {
        let mut sender = Some(sender);
        app.update(|ctx| {
            ctx.observe_model(coordinator, move |coordinator, ctx| {
                if coordinator.read(ctx, |coordinator, _| !coordinator.is_saving_metadata())
                    && let Some(sender) = sender.take()
                {
                    let _ = sender.send(());
                }
            })
        });
    }
    receiver
}

fn fixture(
    app: &mut App,
) -> (
    ModelHandle<BrowserCoordinator>,
    ModelHandle<WorkspaceModel>,
    BrowserSessionId,
    RuntimeBinding,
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
    let snapshot = model.snapshot();
    let coordinator = app.add_model(|_| BrowserCoordinator::restore(Some(Ok(snapshot)), None));
    let binding = coordinator.update(app, |coordinator, ctx| {
        coordinator.observe_workspace(workspace.clone(), ctx);
        let model = coordinator.state.as_mut().unwrap();
        let ticket = model.prepare_runtime(tab).unwrap();
        model.bind_runtime(ticket, "native-first").unwrap()
    });
    (coordinator, workspace, session, binding)
}

#[test]
fn native_state_is_visible_without_changing_saved_metadata_or_agent_control() {
    App::test((), |mut app| async move {
        let (coordinator, _workspace, session, binding) = fixture(&mut app);
        coordinator.update(&mut app, |coordinator, ctx| {
            let before = coordinator.model().unwrap().snapshot();
            let lease = coordinator
                .state
                .as_mut()
                .unwrap()
                .acquire(session, binding.tab_id())
                .unwrap();
            let event = BrowserNavigationState {
                url: "https://redirect.example/".into(),
                title: "Redirected".into(),
                can_go_back: true,
                ..Default::default()
            };
            assert!(coordinator.receive_native_navigation(binding.clone(), Ok(event.clone()), ctx));
            assert_eq!(
                coordinator.native_navigation_state(binding.tab_id(), ctx),
                Some(&Ok(event))
            );
            assert_eq!(coordinator.model().unwrap().snapshot(), before);
            assert!(coordinator.model().unwrap().authorize(lease).is_ok());
        });
    });
}

#[test]
fn replaced_runtime_cannot_publish_state_or_error_and_its_subscription_is_removed() {
    App::test((), |mut app| async move {
        let (coordinator, _workspace, _session, old) = fixture(&mut app);
        coordinator.update(&mut app, |coordinator, ctx| {
            let tab = old.tab_id();
            let task = ctx
                .foreground_executor()
                .spawn(std::future::pending::<()>());
            coordinator
                .native
                .navigation
                .tasks
                .insert(old.clone(), task);
            assert!(coordinator.receive_native_navigation(
                old.clone(),
                Err("old error".into()),
                ctx
            ));
            let model = coordinator.state.as_mut().unwrap();
            assert!(model.detach_runtime(&old));
            let ticket = model.prepare_runtime(tab).unwrap();
            let current = model.bind_runtime(ticket, "native-second").unwrap();
            let event = BrowserNavigationState {
                title: "Current page".into(),
                ..Default::default()
            };
            assert!(coordinator.receive_native_navigation(current, Ok(event.clone()), ctx));
            assert!(!coordinator.receive_native_navigation(
                old.clone(),
                Err("late error".into()),
                ctx
            ));
            coordinator.prune_navigation_observers();
            assert!(!coordinator.native.navigation.tasks.contains_key(&old));
            assert!(!coordinator.native.navigation.latest.contains_key(&old));
            assert_eq!(
                coordinator.native_navigation_state(tab, ctx),
                Some(&Ok(event))
            );
        });
    });
}

#[test]
fn removed_project_denies_late_events_and_releases_subscriptions() {
    App::test((), |mut app| async move {
        let (coordinator, workspace, _session, binding) = fixture(&mut app);
        coordinator.update(&mut app, |coordinator, ctx| {
            let task = ctx
                .foreground_executor()
                .spawn(std::future::pending::<()>());
            coordinator
                .native
                .navigation
                .tasks
                .insert(binding.clone(), task);
            assert!(coordinator.receive_native_navigation(
                binding.clone(),
                Err("diagnostic".into()),
                ctx
            ));
        });
        workspace.update(&mut app, |workspace, ctx| {
            workspace.remove_project(1).unwrap();
            ctx.notify();
        });
        coordinator.update(&mut app, |coordinator, ctx| {
            assert!(!coordinator.receive_native_navigation(
                binding.clone(),
                Ok(BrowserNavigationState::default()),
                ctx
            ));
            assert!(
                coordinator
                    .native_navigation_state(binding.tab_id(), ctx)
                    .is_none()
            );
            coordinator.prune_navigation_observers();
            assert!(coordinator.native.navigation.tasks.is_empty());
            assert!(coordinator.native.navigation.latest.is_empty());
        });
    });
}

#[test]
fn native_documents_publish_after_acknowledgement_and_report_disk_failure() {
    App::test((), |mut app| async move {
        for saved in [Ok(()), Err("disk full".to_owned())] {
            let (coordinator, _workspace, session, binding) = fixture(&mut app);
            let (writer, receiver) = std::sync::mpsc::sync_channel(4);
            let (before, lease) = coordinator.update(&mut app, |coordinator, ctx| {
                coordinator.writer = Some(writer);
                let before = coordinator.model().unwrap().snapshot();
                let lease = coordinator
                    .state
                    .as_mut()
                    .unwrap()
                    .acquire(session, binding.tab_id())
                    .unwrap();
                let document = BrowserNavigationState {
                    document_revision: 1,
                    url: "https://redirect.example/".into(),
                    title: "Redirected".into(),
                    ..Default::default()
                };
                assert!(coordinator.receive_native_navigation(binding.clone(), Ok(document), ctx));
                assert_eq!(coordinator.model().unwrap().snapshot(), before);
                assert!(coordinator.is_saving_metadata());
                (before, lease)
            });
            let ModelEvent::SaveProjectBrowser { snapshot, response } =
                receiver.try_recv().unwrap()
            else {
                panic!("expected browser write")
            };
            assert_eq!(
                snapshot.sessions[0].tabs[0].url.as_str(),
                "https://redirect.example/"
            );
            assert_eq!(snapshot.sessions[0].tabs[0].title, "Redirected");
            let idle = metadata_idle(&mut app, &coordinator);
            response.send(saved.clone()).unwrap();
            idle.await.unwrap();
            coordinator.read(&app, |coordinator, _| {
                assert_eq!(
                    coordinator.model().unwrap().snapshot(),
                    if saved.is_ok() { snapshot } else { before }
                );
                assert_eq!(
                    coordinator.native_document_error(binding.tab_id()),
                    saved.as_ref().err().map(String::as_str)
                );
                assert!(coordinator.model().unwrap().authorize(lease).is_ok());
            });
            assert!(receiver.try_recv().is_err());
            if saved.is_err() {
                coordinator.update(&mut app, |coordinator, ctx| {
                    coordinator
                        .retry_native_document(binding.tab_id(), ctx)
                        .unwrap()
                });
                let ModelEvent::SaveProjectBrowser { snapshot, response } =
                    receiver.try_recv().unwrap()
                else {
                    panic!("expected document retry")
                };
                let idle = metadata_idle(&mut app, &coordinator);
                response.send(Ok(())).unwrap();
                idle.await.unwrap();
                coordinator.read(&app, |coordinator, _| {
                    assert_eq!(coordinator.model().unwrap().snapshot(), snapshot);
                    assert!(
                        coordinator
                            .native_document_error(binding.tab_id())
                            .is_none()
                    );
                    assert!(coordinator.model().unwrap().authorize(lease).is_ok());
                });
            }
        }
    });
}

#[test]
fn initial_blank_placeholder_is_ignored_but_a_native_blank_navigation_is_saved() {
    App::test((), |mut app| async move {
        let (coordinator, _workspace, _session, binding) = fixture(&mut app);
        let (writer, receiver) = std::sync::mpsc::sync_channel(4);
        coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.writer = Some(writer);
            let placeholder = BrowserNavigationState {
                document_revision: 1,
                url: "about:blank".into(),
                ..Default::default()
            };
            assert!(coordinator.receive_native_navigation(binding.clone(), Ok(placeholder), ctx));
            assert!(!coordinator.is_saving_metadata());
            assert!(
                coordinator
                    .retry_native_document(binding.tab_id(), ctx)
                    .is_err()
            );
            assert_eq!(
                coordinator
                    .model()
                    .unwrap()
                    .tab_context(binding.tab_id())
                    .unwrap()
                    .1
                    .url
                    .as_str(),
                "https://saved.example/"
            );
        });
        assert!(receiver.try_recv().is_err());
        coordinator.update(&mut app, |coordinator, ctx| {
            let blank = BrowserNavigationState {
                document_revision: 2,
                source_revision: 1,
                url: "about:blank".into(),
                ..Default::default()
            };
            assert!(coordinator.receive_native_navigation(binding.clone(), Ok(blank), ctx));
        });
        let ModelEvent::SaveProjectBrowser { snapshot, response } = receiver.try_recv().unwrap()
        else {
            panic!("expected explicit blank navigation")
        };
        assert_eq!(snapshot.sessions[0].tabs[0].url.as_str(), "about:blank");
        let idle = metadata_idle(&mut app, &coordinator);
        response.send(Ok(())).unwrap();
        idle.await.unwrap();
        coordinator.read(&app, |coordinator, _| {
            assert_eq!(coordinator.model().unwrap().snapshot(), snapshot)
        });
    });
}

#[test]
fn native_documents_coalesce_behind_a_pending_gui_operation() {
    App::test((), |mut app| async move {
        let (coordinator, _workspace, _session, binding) = fixture(&mut app);
        let (writer, receiver) = std::sync::mpsc::sync_channel(4);
        let pending = coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.writer = Some(writer);
            let pending = coordinator
                .select_project_tab(binding.tab_id(), ctx)
                .unwrap();
            for (document_revision, title) in [(1, "Intermediate"), (2, "Latest")] {
                let document = BrowserNavigationState {
                    document_revision,
                    url: "https://redirect.example/".into(),
                    title: title.into(),
                    ..Default::default()
                };
                assert!(coordinator.receive_native_navigation(binding.clone(), Ok(document), ctx));
            }
            pending
        });
        let ModelEvent::SaveProjectBrowser { response, .. } = receiver.try_recv().unwrap() else {
            panic!("expected GUI write")
        };
        assert!(receiver.try_recv().is_err());
        response.send(Ok(())).unwrap();
        pending.wait().await.unwrap();
        let ModelEvent::SaveProjectBrowser { snapshot, response } = receiver.try_recv().unwrap()
        else {
            panic!("expected coalesced document write")
        };
        assert_eq!(snapshot.sessions[0].tabs[0].title, "Latest");
        assert_eq!(snapshot.sessions[0].selected_tab, Some(binding.tab_id()));
        let idle = metadata_idle(&mut app, &coordinator);
        response.send(Ok(())).unwrap();
        idle.await.unwrap();
        coordinator.read(&app, |coordinator, _| {
            assert_eq!(coordinator.model().unwrap().snapshot(), snapshot)
        });
        assert!(receiver.try_recv().is_err());
    });
}

#[test]
fn a_close_requested_during_a_save_happens_after_it() {
    App::test((), |mut app| async move {
        for saved in [Ok(()), Err("disk full".to_owned())] {
            let (coordinator, _workspace, _session, binding) = fixture(&mut app);
            let (writer, receiver) = std::sync::mpsc::sync_channel(4);
            let tab = binding.tab_id();
            let pending = coordinator.update(&mut app, |coordinator, ctx| {
                coordinator.writer = Some(writer);
                let pending = coordinator.select_project_tab(tab, ctx).unwrap();
                let close = BrowserNavigationState {
                    close_requested: true,
                    ..Default::default()
                };
                for _ in 0..2 {
                    assert!(coordinator.receive_native_navigation(
                        binding.clone(),
                        Ok(close.clone()),
                        ctx
                    ));
                }
                assert_eq!(coordinator.native.navigation.close_requests.len(), 1);
                pending
            });
            let ModelEvent::SaveProjectBrowser { response, .. } = receiver.try_recv().unwrap()
            else {
                panic!("expected browser write")
            };
            assert!(receiver.try_recv().is_err());
            response.send(saved).unwrap();
            let _ = pending.wait().await;
            let ModelEvent::SaveProjectBrowser { snapshot, response } =
                receiver.try_recv().unwrap()
            else {
                panic!("expected the queued close")
            };
            assert!(snapshot.sessions[0].tabs.is_empty());
            let idle = metadata_idle(&mut app, &coordinator);
            response.send(Ok(())).unwrap();
            idle.await.unwrap();
            coordinator.read(&app, |coordinator, _| {
                assert!(coordinator.model().unwrap().tab_context(tab).is_err());
                assert!(coordinator.native.navigation.close_requests.is_empty());
            });
        }
    });
}

#[test]
fn a_dead_browser_releases_its_pages_and_only_the_first_crash_recovers_alone() {
    App::test((), |mut app| async move {
        let (coordinator, _workspace, _session, binding) = fixture(&mut app);
        coordinator.update(&mut app, |coordinator, ctx| {
            coordinator.native.runtime = Some(
                warpui::windowing::winit::browser::NativeBrowserRuntime::new(r"C:\profile".into()),
            );
            let event = BrowserNavigationState {
                failure: Some(BrowserProcessFailure::Browser),
                ..Default::default()
            };
            assert!(!coordinator.receive_native_navigation(binding.clone(), Ok(event), ctx));
            assert!(coordinator.native.runtime.is_none());
            assert!(coordinator.native.browser_crash.is_some());
        });
    });
}
