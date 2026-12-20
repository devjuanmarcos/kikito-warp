use super::*;
use crate::ProjectId;

fn owner() -> SessionOwner {
    SessionOwner {
        project_id: ProjectId::new(1).unwrap(),
        terminal_session_id: None,
    }
}

#[test]
fn creation_stays_unpublished_until_commit_and_matches_its_saved_snapshot() {
    let mut model = BrowserModel::default();
    let prepared = model
        .prepare_open_tab(owner(), "https://example.com/")
        .unwrap();
    let tab = prepared.tab_id();
    let saved = prepared.snapshot().clone();
    assert!(model.tab_context(tab).is_err());
    assert!(model.snapshot().sessions.is_empty());
    assert_eq!(model.commit_open_tab(prepared).unwrap(), tab);
    assert_eq!(model.snapshot(), saved);
}

#[test]
fn stale_creation_cannot_restore_a_deleted_project() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner()).unwrap();
    model.open_tab(session, "about:blank").unwrap();
    let prepared = model.prepare_open_tab(owner(), "about:blank").unwrap();
    model.remove_project(owner().project_id);
    assert_eq!(
        model.commit_open_tab(prepared),
        Err(BrowserError::StaleMetadata)
    );
    assert!(model.snapshot().sessions.is_empty());
}

#[test]
fn competing_creations_do_not_overwrite_each_other() {
    let mut model = BrowserModel::default();
    let first = model
        .prepare_open_tab(owner(), "https://first.example/")
        .unwrap();
    let second = model
        .prepare_open_tab(owner(), "https://second.example/")
        .unwrap();
    let first_id = model.commit_open_tab(first).unwrap();
    assert_eq!(
        model.commit_open_tab(second),
        Err(BrowserError::StaleMetadata)
    );
    assert_eq!(
        model.tab_context(first_id).unwrap().1.url.as_str(),
        "https://first.example/"
    );
}

#[test]
fn invalid_creation_does_not_mutate_metadata() {
    let model = BrowserModel::default();
    assert!(
        model
            .prepare_open_tab(owner(), "file:///C:/Windows")
            .is_err()
    );
    assert!(model.snapshot().sessions.is_empty());
}

#[test]
fn publication_preserves_existing_runtime_lease_and_inflight_command() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner()).unwrap();
    let old = model.open_tab(session, "about:blank").unwrap();
    let prepared = model
        .prepare_open_tab(owner(), "https://new.example/")
        .unwrap();
    let attachment = model.prepare_runtime(old).unwrap();
    let binding = model
        .bind_runtime(attachment, "existing-native-target")
        .unwrap();
    let lease = model.acquire(session, old).unwrap();
    let command = model.begin_runtime_command(lease, &binding).unwrap();
    let new = model.commit_open_tab(prepared).unwrap();
    assert_eq!(model.runtime_binding(old), Some(&binding));
    assert!(model.authorize_runtime(lease, &binding).is_ok());
    assert!(!model.runtime_is_drained(old));
    assert!(model.finish_runtime_command(command));
    assert!(model.tab_context(new).is_ok());
}

#[test]
fn durable_creations_keep_project_and_terminal_groups_distinct() {
    let mut model = BrowserModel::default();
    let terminal = uuid::Uuid::new_v4();
    let owners = [
        owner(),
        SessionOwner {
            terminal_session_id: Some(terminal),
            ..owner()
        },
        SessionOwner {
            project_id: ProjectId::new(2).unwrap(),
            ..owner()
        },
    ];
    let mut tabs = Vec::new();
    for owner in owners {
        let prepared = model
            .prepare_open_tab(owner, "https://same.example/")
            .unwrap();
        tabs.push(model.commit_open_tab(prepared).unwrap());
    }
    assert_eq!(model.snapshot().sessions.len(), 3);
    for (owner, tab) in owners.into_iter().zip(tabs) {
        assert_eq!(model.tab_context(tab).unwrap().0, owner);
    }
}

#[test]
fn unrelated_project_removal_does_not_reject_or_restore_the_deleted_project() {
    let mut model = BrowserModel::default();
    let other = SessionOwner {
        project_id: ProjectId::new(2).unwrap(),
        ..owner()
    };
    let session = model.ensure_session(other).unwrap();
    model.open_tab(session, "about:blank").unwrap();
    let prepared = model
        .prepare_open_tab(owner(), "https://new.example/")
        .unwrap();
    model.remove_project(other.project_id);
    let tab = model.commit_open_tab(prepared).unwrap();
    assert_eq!(model.tab_context(tab).unwrap().0, owner());
    assert_eq!(model.snapshot().sessions.len(), 1);
    assert_eq!(model.snapshot().sessions[0].owner, owner());
}
