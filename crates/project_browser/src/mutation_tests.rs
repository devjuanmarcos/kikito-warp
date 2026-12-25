use super::*;
use crate::{BrowserSessionId, ProjectId};

fn fixture() -> (BrowserModel, BrowserSessionId, BrowserTabId, BrowserTabId) {
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    let first = model.open_tab(session, "https://first.example/").unwrap();
    let second = model.open_tab(session, "https://second.example/").unwrap();
    (model, session, first, second)
}

#[test]
fn selection_is_unpublished_until_commit_and_preserves_agent_lease() {
    let (mut model, session, first, second) = fixture();
    let lease = model.acquire(session, first).unwrap();
    let prepared = model
        .prepare_user_tab_mutation(second, TabMutation::Select)
        .unwrap();
    let saved = prepared.snapshot().clone();
    assert_eq!(model.session(session).unwrap().selected_tab, Some(first));
    model.commit_user_tab_mutation(prepared).unwrap();
    assert_eq!(model.snapshot(), saved);
    assert_eq!(model.session(session).unwrap().selected_tab, Some(second));
    assert!(model.authorize(lease).is_ok());
}

#[test]
fn navigation_changes_only_metadata_after_human_control_and_commit() {
    let (mut model, _, first, second) = fixture();
    assert!(matches!(
        model.prepare_user_tab_mutation(
            first,
            TabMutation::navigate("https://new.example/").unwrap()
        ),
        Err(BrowserError::HumanControlRequired)
    ));
    let ticket = model.prepare_runtime(first).unwrap();
    let binding = model.bind_runtime(ticket, "native-first").unwrap();
    model.take_control(first).unwrap();
    let prepared = model
        .prepare_user_tab_mutation(
            first,
            TabMutation::navigate("https://new.example/").unwrap(),
        )
        .unwrap();
    let saved = prepared.snapshot().clone();
    assert_eq!(
        model.tab_context(first).unwrap().1.url.as_str(),
        "https://first.example/"
    );
    model.commit_user_tab_mutation(prepared).unwrap();
    assert_eq!(model.snapshot(), saved);
    assert_eq!(model.runtime_binding(first), Some(&binding));
    assert_eq!(
        model.tab_context(second).unwrap().1.url.as_str(),
        "https://second.example/"
    );
}

#[test]
fn navigation_requires_drain_and_revalidates_human_control_after_waiting() {
    let (mut model, session, first, _) = fixture();
    let ticket = model.prepare_runtime(first).unwrap();
    let binding = model.bind_runtime(ticket, "native-first").unwrap();
    let lease = model.acquire(session, first).unwrap();
    let command = model.begin_runtime_command(lease, &binding).unwrap();
    model.take_control(first).unwrap();
    assert!(model.authorize(lease).is_err());
    assert!(matches!(
        model.prepare_user_tab_mutation(
            first,
            TabMutation::navigate("https://new.example/").unwrap()
        ),
        Err(BrowserError::RuntimeDraining)
    ));
    model.finish_runtime_command(command);
    let prepared = model
        .prepare_user_tab_mutation(
            first,
            TabMutation::navigate("https://new.example/").unwrap(),
        )
        .unwrap();
    model.return_control(first).unwrap();
    assert_eq!(
        model.commit_user_tab_mutation(prepared),
        Err(BrowserError::HumanControlRequired)
    );
    assert_eq!(
        model.tab_context(first).unwrap().1.url.as_str(),
        "https://first.example/"
    );
}

#[test]
fn close_retains_issued_work_for_native_drain_and_preserves_other_tab_control() {
    let (mut model, session, first, second) = fixture();
    let ticket = model.prepare_runtime(first).unwrap();
    let binding = model.bind_runtime(ticket, "native-first").unwrap();
    let lease = model.acquire(session, first).unwrap();
    let other = model.acquire(session, second).unwrap();
    let command = model.begin_runtime_command(lease, &binding).unwrap();
    model.take_control(first).unwrap();
    let prepared = model
        .prepare_user_tab_mutation(first, TabMutation::Close)
        .unwrap();
    assert!(model.tab_context(first).is_ok());
    model.commit_user_tab_mutation(prepared).unwrap();
    assert!(model.tab_context(first).is_err());
    assert!(model.runtime_binding(first).is_none());
    assert!(!model.runtime_is_drained(first));
    assert_eq!(model.session(session).unwrap().selected_tab, Some(second));
    assert!(model.authorize(other).is_ok());
    assert!(model.finish_runtime_command(command.clone()));
    assert!(!model.finish_runtime_command(command));
}

#[test]
fn staged_mutation_does_not_restore_a_removed_other_project_or_overwrite_target_edits() {
    let (mut model, session, first, second) = fixture();
    let other = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(2).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    model.open_tab(other, "about:blank").unwrap();
    let prepared = model
        .prepare_user_tab_mutation(second, TabMutation::Select)
        .unwrap();
    model.remove_project(ProjectId::new(2).unwrap());
    model.commit_user_tab_mutation(prepared).unwrap();
    assert_eq!(model.snapshot().sessions.len(), 1);
    let prepared = model
        .prepare_user_tab_mutation(first, TabMutation::Select)
        .unwrap();
    model.set_pinned(first, true).unwrap();
    assert_eq!(
        model.commit_user_tab_mutation(prepared),
        Err(BrowserError::StaleMetadata)
    );
    assert_eq!(model.session(session).unwrap().selected_tab, Some(second));
    assert!(model.tab_context(first).unwrap().1.pinned);
}

#[test]
fn navigation_rejects_unsupported_urls_even_when_constructed_directly() {
    let (mut model, _, first, _) = fixture();
    model.take_control(first).unwrap();
    assert!(TabMutation::navigate("javascript:alert(1)").is_err());
    assert!(matches!(
        model.prepare_user_tab_mutation(
            first,
            TabMutation::Navigate(Url::parse("file:///C:/Windows").unwrap())
        ),
        Err(BrowserError::InvalidUrl)
    ));
}

#[test]
fn pinning_moves_a_tab_before_the_unpinned_ones_without_taking_control() {
    let (mut model, session, first, second) = fixture();
    let order = |model: &BrowserModel| -> Vec<BrowserTabId> {
        let tabs = &model.session(session).unwrap().tabs;
        tabs.iter().map(|tab| tab.id).collect()
    };
    assert_eq!(order(&model), [first, second]);
    let prepared = model
        .prepare_user_tab_mutation(second, TabMutation::Pin(true))
        .unwrap();
    model.commit_user_tab_mutation(prepared).unwrap();
    assert_eq!(order(&model), [second, first]);
    assert!(model.tab_context(second).unwrap().1.pinned);
    assert!(!model.is_human_controlled(second));

    let prepared = model
        .prepare_user_tab_mutation(second, TabMutation::Pin(false))
        .unwrap();
    model.commit_user_tab_mutation(prepared).unwrap();
    assert!(!model.tab_context(second).unwrap().1.pinned);
}
