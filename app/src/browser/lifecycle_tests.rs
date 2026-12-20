use std::time::Duration;

use super::*;

fn page(key: u32, hidden_for: Option<Duration>) -> PageSnapshot<u32> {
    PageSnapshot {
        key,
        hidden_for,
        suspend_requested: false,
        project_active: true,
        busy: false,
    }
}

fn secs(seconds: u64) -> Option<Duration> {
    Some(Duration::from_secs(seconds))
}

#[test]
fn shown_pages_are_left_alone() {
    let pages = [page(1, None)];
    assert!(plan(&pages).is_empty());
    assert_eq!(next_check(&pages), None);
}

#[test]
fn recently_hidden_pages_wait_before_suspending() {
    let pages = [page(1, secs(2))];
    assert!(plan(&pages).is_empty());
    assert_eq!(next_check(&pages), secs(3));
}

#[test]
fn hidden_pages_are_suspended_once() {
    let mut hidden = page(1, Some(SUSPEND_AFTER));
    assert_eq!(plan(&[hidden]), vec![(1, PageAction::Suspend)]);
    hidden.suspend_requested = true;
    assert!(plan(&[hidden]).is_empty());
    assert_eq!(next_check(&[hidden]), Some(RETIRE_AFTER - SUSPEND_AFTER));
}

#[test]
fn long_hidden_pages_are_retired() {
    let mut hidden = page(1, Some(RETIRE_AFTER));
    hidden.suspend_requested = true;
    assert_eq!(plan(&[hidden]), vec![(1, PageAction::Retire)]);
    hidden.suspend_requested = false;
    assert_eq!(plan(&[hidden]), vec![(1, PageAction::Retire)]);
}

#[test]
fn pages_of_inactive_projects_are_retired_sooner() {
    let mut hidden = page(1, Some(RETIRE_UNSELECTED_AFTER));
    assert_eq!(plan(&[hidden]), vec![(1, PageAction::Suspend)]);
    hidden.project_active = false;
    assert_eq!(plan(&[hidden]), vec![(1, PageAction::Retire)]);
}

#[test]
fn busy_pages_are_kept_and_rechecked() {
    let mut hidden = page(1, Some(RETIRE_AFTER * 2));
    hidden.busy = true;
    assert!(plan(&[hidden]).is_empty());
    assert_eq!(next_check(&[hidden]), Some(RECHECK_BUSY_AFTER));
}

#[test]
fn overdue_pages_are_checked_after_a_minimum_delay() {
    let mut hidden = page(1, Some(RETIRE_AFTER * 2));
    hidden.suspend_requested = true;
    assert_eq!(next_check(&[hidden]), secs(1));
}

#[test]
fn the_earliest_deadline_wins() {
    let mut suspended = page(1, secs(30));
    suspended.suspend_requested = true;
    let pages = [suspended, page(2, secs(1)), page(3, None)];
    assert_eq!(next_check(&pages), secs(4));
    assert!(plan(&pages).is_empty());
}

#[test]
fn each_page_gets_its_own_action() {
    let mut inactive = page(3, secs(90));
    inactive.project_active = false;
    let pages = [page(1, secs(10)), page(2, None), inactive];
    assert_eq!(
        plan(&pages),
        vec![(1, PageAction::Suspend), (3, PageAction::Retire)]
    );
}
