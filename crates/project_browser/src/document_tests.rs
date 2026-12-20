use super::*;
use crate::{BrowserSessionId, ProjectId};

fn fixture() -> (BrowserModel, BrowserSessionId, RuntimeBinding) {
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    let tab = model.open_tab(session, "https://saved.example/").unwrap();
    let ticket = model.prepare_runtime(tab).unwrap();
    let binding = model.bind_runtime(ticket, "native-first").unwrap();
    (model, session, binding)
}

#[test]
fn document_publication_preserves_lease_binding_and_issued_commands() {
    let (mut model, session, binding) = fixture();
    let lease = model.acquire(session, binding.tab_id()).unwrap();
    let command = model.begin_runtime_command(lease, &binding).unwrap();
    let before = model.snapshot();
    let prepared = model
        .prepare_document_update(&binding, "https://redirect.example/", "Redirected".into())
        .unwrap()
        .unwrap();
    let saved = prepared.snapshot().clone();
    assert_eq!(model.snapshot(), before);
    model.commit_document_update(prepared).unwrap();
    assert_eq!(model.snapshot(), saved);
    assert_eq!(
        model.tab_context(binding.tab_id()).unwrap().1.title,
        "Redirected"
    );
    assert_eq!(model.runtime_binding(binding.tab_id()), Some(&binding));
    assert!(model.authorize(lease).is_ok());
    assert!(model.finish_runtime_command(command));
}

#[test]
fn document_update_does_not_revoke_human_control() {
    let (mut model, _, binding) = fixture();
    model.take_control(binding.tab_id()).unwrap();
    let prepared = model
        .prepare_document_update(&binding, "https://saved.example/", "New title".into())
        .unwrap()
        .unwrap();
    model.commit_document_update(prepared).unwrap();
    assert!(model.authorize_human_input(&binding).is_ok());
}

#[test]
fn unchanged_documents_do_not_request_another_write() {
    let (model, _, binding) = fixture();
    assert!(
        model
            .prepare_document_update(&binding, "https://saved.example/", String::new())
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        model.prepare_document_update(&binding, "file:///C:/Windows", String::new()),
        Err(BrowserError::InvalidUrl)
    ));
}

#[test]
fn replacing_the_controller_invalidates_a_staged_document() {
    let (mut model, _, binding) = fixture();
    let prepared = model
        .prepare_document_update(&binding, "https://old.example/", "Old".into())
        .unwrap()
        .unwrap();
    assert!(model.detach_runtime(&binding));
    let ticket = model.prepare_runtime(binding.tab_id()).unwrap();
    model.bind_runtime(ticket, "native-second").unwrap();
    assert_eq!(
        model.commit_document_update(prepared),
        Err(BrowserError::StaleRuntime)
    );
    assert!(matches!(
        model.prepare_document_update(&binding, "https://old.example/", String::new()),
        Err(BrowserError::StaleRuntime)
    ));
    assert_eq!(
        model.tab_context(binding.tab_id()).unwrap().1.url.as_str(),
        "https://saved.example/"
    );
}

#[test]
fn document_commit_preserves_removed_projects_and_rejects_target_changes() {
    let (mut model, _, binding) = fixture();
    let other = ProjectId::new(2).unwrap();
    let session = model
        .ensure_session(SessionOwner {
            project_id: other,
            terminal_session_id: None,
        })
        .unwrap();
    model.open_tab(session, "about:blank").unwrap();
    let prepared = model
        .prepare_document_update(&binding, "https://saved.example/", "New title".into())
        .unwrap()
        .unwrap();
    model.remove_project(other);
    model.commit_document_update(prepared).unwrap();
    assert_eq!(model.snapshot().sessions.len(), 1);
    let prepared = model
        .prepare_document_update(&binding, "https://redirect.example/", "Redirected".into())
        .unwrap()
        .unwrap();
    model.set_pinned(binding.tab_id(), true).unwrap();
    assert_eq!(
        model.commit_document_update(prepared),
        Err(BrowserError::StaleMetadata)
    );
    let (_, tab) = model.tab_context(binding.tab_id()).unwrap();
    assert!(tab.pinned);
    assert_eq!(tab.title, "New title");
}
