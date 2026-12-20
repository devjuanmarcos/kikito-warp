use warp_util::standardized_path::StandardizedPath;

use super::{AutoIndexDecision, AutoIndexRequest, AutoIndexScheduler, MAX_CONCURRENT_AUTO_INDEXES};

fn path(path: &str) -> StandardizedPath {
    StandardizedPath::try_new(path).unwrap()
}

const CODE: AutoIndexRequest = AutoIndexRequest::Opportunistic { non_code: false };
const NON_CODE: AutoIndexRequest = AutoIndexRequest::Opportunistic { non_code: true };

#[test]
fn queues_everything_without_focus_tracking() {
    let mut scheduler = AutoIndexScheduler::default();
    assert_eq!(
        scheduler.request(path("/a"), 1, CODE),
        AutoIndexDecision::Queued
    );
    assert_eq!(
        scheduler.request(path("/b"), 2, NON_CODE),
        AutoIndexDecision::Queued
    );
    assert_eq!(
        scheduler.request(path("/a"), 1, CODE),
        AutoIndexDecision::AlreadyScheduled
    );
    assert_eq!(scheduler.queued_len(), 2);
}

#[test]
fn concurrency_is_bounded() {
    let mut scheduler = AutoIndexScheduler::default();
    for (index, root) in ["/a", "/b", "/c", "/d"].into_iter().enumerate() {
        scheduler.request(path(root), index, CODE);
    }
    let mut started = Vec::new();
    while let Some((root, _)) = scheduler.pop_ready(|_| true) {
        started.push(root);
    }
    assert_eq!(started.len(), MAX_CONCURRENT_AUTO_INDEXES);

    // Once a running index finishes, the next queued repository can start.
    let finished = started[0].clone();
    assert!(scheduler.pop_ready(|root| root != &finished).is_some());
    assert!(scheduler.pop_ready(|root| root != &finished).is_none());
}

#[test]
fn defers_unfocused_repositories_until_focused() {
    let mut scheduler = AutoIndexScheduler::default();
    scheduler.enable_focus_tracking();
    scheduler.set_active_paths(vec![path("/work/active/src")]);

    assert_eq!(
        scheduler.request(path("/work/active"), 1, CODE),
        AutoIndexDecision::Queued
    );
    assert_eq!(
        scheduler.request(path("/work/background"), 2, CODE),
        AutoIndexDecision::Deferred
    );
    assert_eq!(scheduler.deferred_len(), 1);

    scheduler.set_active_paths(vec![path("/work/background")]);
    assert_eq!(scheduler.deferred_len(), 0);
    let (first, _) = scheduler.pop_ready(|_| true).unwrap();
    assert_eq!(first, path("/work/background"));
}

#[test]
fn non_code_folders_wait_for_explicit_demand() {
    let mut scheduler = AutoIndexScheduler::default();
    scheduler.enable_focus_tracking();
    scheduler.set_active_paths(vec![path("/vault")]);

    assert_eq!(
        scheduler.request(path("/vault"), 1, NON_CODE),
        AutoIndexDecision::Deferred
    );
    scheduler.set_active_paths(vec![path("/vault/notes")]);
    assert_eq!(scheduler.deferred_len(), 1);

    let (root, handle) = scheduler
        .take_pending_for_path(&path("/vault/notes"))
        .unwrap();
    assert_eq!((root, handle), (path("/vault"), 1));
    assert_eq!(scheduler.deferred_len(), 0);
}

#[test]
fn required_requests_start_immediately() {
    let mut scheduler = AutoIndexScheduler::default();
    scheduler.enable_focus_tracking();
    scheduler.request(path("/repo"), 1, CODE);
    assert_eq!(
        scheduler.request(path("/repo"), 1, AutoIndexRequest::Required),
        AutoIndexDecision::StartNow
    );
    assert_eq!(scheduler.deferred_len(), 0);
    assert_eq!(scheduler.queued_len(), 0);
}

#[test]
fn forget_drops_all_scheduling_state() {
    let mut scheduler = AutoIndexScheduler::default();
    scheduler.enable_focus_tracking();
    scheduler.request(path("/repo"), 1, CODE);
    scheduler.forget(&path("/repo"));
    assert!(scheduler.take_pending_for_path(&path("/repo")).is_none());
}
