use std::sync::mpsc::sync_channel;

use futures::executor::block_on;
use project_browser::{ProjectId, SessionOwner};

use super::*;

fn snapshot(url: &str) -> BrowserSnapshot {
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    model.open_tab(session, url).unwrap();
    model.snapshot()
}

#[test]
fn snapshots_are_queued_in_request_order_even_when_futures_are_awaited_in_reverse() {
    let (sender, receiver) = sync_channel(2);
    let older = snapshot("https://example.com/older");
    let newer = snapshot("https://example.com/newer");
    let first = BrowserCoordinator::restore(Some(Ok(older.clone())), Some(sender.clone()));
    let second = BrowserCoordinator::restore(Some(Ok(newer.clone())), Some(sender));
    let first_save = first.persist_current();
    let second_save = second.persist_current();
    drop(first);
    drop(second);
    for expected in [older, newer] {
        let ModelEvent::SaveProjectBrowser { snapshot, response } = receiver.try_recv().unwrap()
        else {
            panic!("expected browser snapshot write");
        };
        assert_eq!(snapshot, expected);
        response.send(Ok(())).unwrap();
    }
    block_on(second_save).unwrap();
    block_on(first_save).unwrap();
}

#[test]
fn full_queue_reports_failure_without_displacing_the_earlier_snapshot() {
    let (sender, receiver) = sync_channel(1);
    let original = snapshot("https://example.com/");
    let coordinator = BrowserCoordinator::restore(Some(Ok(original.clone())), Some(sender));
    let first = coordinator.persist_current();
    assert!(block_on(coordinator.persist_current()).is_err());
    let ModelEvent::SaveProjectBrowser { snapshot, response } = receiver.try_recv().unwrap() else {
        panic!("expected browser snapshot write");
    };
    assert_eq!(snapshot, original);
    response.send(Ok(())).unwrap();
    block_on(first).unwrap();
}

#[test]
fn corrupt_restore_does_not_enqueue_an_empty_replacement() {
    let (sender, receiver) = sync_channel(1);
    let coordinator =
        BrowserCoordinator::restore(Some(Err("invalid snapshot".into())), Some(sender));
    assert!(!coordinator.can_save());
    assert_eq!(
        block_on(coordinator.persist_current()),
        Err("invalid snapshot".to_owned())
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn stopped_writer_does_not_report_a_snapshot_as_saved() {
    let (sender, receiver) = sync_channel(1);
    let coordinator =
        BrowserCoordinator::restore(Some(Ok(snapshot("https://example.com/"))), Some(sender));
    let saved = coordinator.persist_current();
    drop(receiver);
    assert!(block_on(saved).is_err());
}
