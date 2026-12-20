use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;
use crate::{ProjectId, SessionOwner};

fn session(model: &mut BrowserModel, project: u64, terminal: u128) -> crate::BrowserSessionId {
    model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(project).unwrap(),
            terminal_session_id: Some(Uuid::from_u128(terminal)),
        })
        .unwrap()
}

fn attach(model: &mut BrowserModel, tab: BrowserTabId, target: &str) -> RuntimeBinding {
    let ticket = model.prepare_runtime(tab).unwrap();
    model.bind_runtime(ticket, target).unwrap()
}

#[test]
fn equal_urls_resolve_by_lease_and_never_by_another_tabs_target() {
    let mut model = BrowserModel::default();
    let a = session(&mut model, 1, 1);
    let b = session(&mut model, 2, 2);
    let tab_a = model.open_tab(a, "https://same.example/").unwrap();
    let tab_b = model.open_tab(b, "https://same.example/").unwrap();
    let binding_a = attach(&mut model, tab_a, "target-a");
    let binding_b = attach(&mut model, tab_b, "target-b");
    let lease_a = model.acquire(a, tab_a).unwrap();
    let lease_b = model.acquire(b, tab_b).unwrap();
    assert_eq!(model.resolve_runtime(lease_a), Ok(&binding_a));
    assert_eq!(model.resolve_runtime(lease_b), Ok(&binding_b));
    assert_eq!(
        model.authorize_runtime(lease_a, &binding_b),
        Err(BrowserError::StaleRuntime)
    );
    assert_eq!(model.acquire(a, tab_b), Err(BrowserError::AccessDenied));
}

#[test]
fn pending_creation_is_exclusive_and_cancellation_revokes_waiting_access() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let lease = model.acquire(owner, tab).unwrap();
    let ticket = model.prepare_runtime(tab).unwrap();
    assert_eq!(ticket.tab_id(), tab);
    assert_eq!(model.prepare_runtime(tab), Err(BrowserError::RuntimeBusy));
    assert_eq!(
        model.resolve_runtime(lease),
        Err(BrowserError::RuntimeUnavailable)
    );
    assert!(model.cancel_runtime_attachment(ticket));
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
    let current = model.prepare_runtime(tab).unwrap();
    assert!(!model.cancel_runtime_attachment(ticket));
    assert_eq!(
        model.bind_runtime(ticket, "late"),
        Err(BrowserError::StaleRuntime)
    );
    let bound = model.bind_runtime(current, "current").unwrap();
    let current_lease = model.acquire(owner, tab).unwrap();
    assert!(!model.cancel_runtime_attachment(current));
    assert_eq!(model.authorize_runtime(current_lease, &bound), Ok(()));
    assert_eq!(
        model.bind_runtime(current, "replacement"),
        Err(BrowserError::RuntimeBusy)
    );
}

#[test]
fn duplicate_or_empty_target_cannot_displace_an_existing_binding() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let a = model.open_tab(owner, "about:blank").unwrap();
    let b = model.open_tab(owner, "about:blank").unwrap();
    let first = attach(&mut model, a, "same-target");
    let pending = model.prepare_runtime(b).unwrap();
    assert_eq!(
        model.bind_runtime(pending, ""),
        Err(BrowserError::InvalidTargetId)
    );
    assert_eq!(
        model.bind_runtime(pending, "same-target"),
        Err(BrowserError::DuplicateTarget)
    );
    let second = model.bind_runtime(pending, "other-target").unwrap();
    let lease = model.acquire(owner, a).unwrap();
    assert_eq!(model.resolve_runtime(lease), Ok(&first));
    assert_eq!(second.tab_id(), b);
}

#[test]
fn replacement_reusing_target_id_rejects_old_commands_events_and_detach() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let old = attach(&mut model, tab, "reused-id");
    let old_lease = model.acquire(owner, tab).unwrap();
    assert!(model.detach_runtime(&old));
    let current = attach(&mut model, tab, "reused-id");
    let lease = model.acquire(owner, tab).unwrap();
    assert_ne!(old, current);
    assert_eq!(
        model.authorize_runtime(old_lease, &current),
        Err(BrowserError::StaleLease)
    );
    assert_eq!(
        model.authorize_runtime(lease, &old),
        Err(BrowserError::StaleRuntime)
    );
    model
        .update_document_from_runtime(&current, "https://current.example/", "current".into())
        .unwrap();
    let snapshot = model.snapshot();
    assert_eq!(
        model.update_document_from_runtime(&old, "https://old.example/", "old".into()),
        Err(BrowserError::StaleRuntime)
    );
    assert_eq!(model.snapshot(), snapshot);
    assert!(!model.detach_runtime(&old));
    assert_eq!(model.authorize_runtime(lease, &current), Ok(()));
}

#[test]
fn moving_away_and_back_invalidates_pending_creation() {
    let mut model = BrowserModel::default();
    let a = session(&mut model, 1, 1);
    let b = session(&mut model, 2, 2);
    let tab = model.open_tab(a, "about:blank").unwrap();
    let old = model.prepare_runtime(tab).unwrap();
    model.move_tab_as_user(tab, b).unwrap();
    model.move_tab_as_user(tab, a).unwrap();
    let current = model.prepare_runtime(tab).unwrap();
    assert_eq!(
        model.bind_runtime(old, "late"),
        Err(BrowserError::StaleRuntime)
    );
    assert!(!model.cancel_runtime_attachment(old));
    assert!(model.bind_runtime(current, "current").is_ok());
}

#[test]
fn closing_or_deleting_a_project_rejects_late_controller_completion() {
    for delete_project in [false, true] {
        let mut model = BrowserModel::default();
        let owner = session(&mut model, 1, 1);
        let pending_tab = model.open_tab(owner, "about:blank").unwrap();
        let live_tab = model.open_tab(owner, "about:blank").unwrap();
        let pending = model.prepare_runtime(pending_tab).unwrap();
        let live = attach(&mut model, live_tab, "live");
        let lease = model.acquire(owner, live_tab).unwrap();
        if delete_project {
            assert_eq!(model.remove_project(ProjectId::new(1).unwrap()).len(), 2);
        } else {
            model.close_tab_as_user(pending_tab).unwrap();
            model.close_tab_as_user(live_tab).unwrap();
        }
        assert_eq!(
            model.bind_runtime(pending, "late"),
            Err(BrowserError::StaleRuntime)
        );
        assert!(!model.detach_runtime(&live));
        assert!(!model.cancel_runtime_attachment(pending));
        assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
        assert_eq!(
            model.prepare_runtime(live_tab),
            Err(BrowserError::MissingTab)
        );
    }
}

#[test]
fn moving_a_live_tab_invalidates_its_binding_but_same_group_is_idempotent() {
    let mut model = BrowserModel::default();
    let a = session(&mut model, 1, 1);
    let b = session(&mut model, 2, 2);
    let tab = model.open_tab(a, "about:blank").unwrap();
    let binding = attach(&mut model, tab, "original");
    let lease = model.acquire(a, tab).unwrap();
    model.move_tab_as_user(tab, a).unwrap();
    assert_eq!(model.authorize_runtime(lease, &binding), Ok(()));
    let missing = crate::BrowserSessionId(Uuid::new_v4());
    assert_eq!(
        model.move_tab_as_user(tab, missing),
        Err(BrowserError::MissingSession)
    );
    assert_eq!(model.authorize_runtime(lease, &binding), Ok(()));
    model.move_tab_as_user(tab, b).unwrap();
    assert_eq!(
        model.authorize_runtime(lease, &binding),
        Err(BrowserError::StaleLease)
    );
    assert!(!model.detach_runtime(&binding));
    let new_lease = model.acquire(b, tab).unwrap();
    assert_eq!(
        model.resolve_runtime(new_lease),
        Err(BrowserError::RuntimeUnavailable)
    );
    let replacement = attach(&mut model, tab, "replacement");
    assert_eq!(model.resolve_runtime(new_lease), Ok(&replacement));
    assert_eq!(
        model.update_document_from_runtime(&binding, "https://stale.example/", "stale".into()),
        Err(BrowserError::StaleRuntime)
    );
}

#[test]
fn restoration_keeps_metadata_but_never_restores_runtime_capabilities() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "https://example.com/").unwrap();
    let old = attach(&mut model, tab, "native-only-target");
    let old_lease = model.acquire(owner, tab).unwrap();
    let snapshot = model.snapshot();
    assert!(
        !serde_json::to_string(&snapshot)
            .unwrap()
            .contains("native-only-target")
    );
    let mut restored = BrowserModel::restore(snapshot.clone()).unwrap();
    assert_eq!(restored.snapshot(), snapshot);
    assert_eq!(restored.authorize(old_lease), Err(BrowserError::StaleLease));
    let lease = restored.acquire(owner, tab).unwrap();
    assert_eq!(
        restored.resolve_runtime(lease),
        Err(BrowserError::RuntimeUnavailable)
    );
    let current = attach(&mut restored, tab, "native-only-target");
    assert_ne!(current, old);
    assert_eq!(
        restored.authorize_runtime(lease, &old),
        Err(BrowserError::StaleRuntime)
    );
}

#[test]
fn human_takeover_preserves_runtime_but_revokes_agent_access() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let peer = session(&mut model, 1, 2);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let bound = attach(&mut model, tab, "target");
    model.grant_access(tab, peer).unwrap();
    let lease = model.acquire(peer, tab).unwrap();
    assert_eq!(model.resolve_runtime(lease), Ok(&bound));
    model.take_control(tab).unwrap();
    assert_eq!(
        model.authorize_runtime(lease, &bound),
        Err(BrowserError::StaleLease)
    );
    assert_eq!(model.acquire(peer, tab), Err(BrowserError::HumanControl));
    model
        .update_document_from_runtime(&bound, "https://human.example/", "human".into())
        .unwrap();
    model.return_control(tab).unwrap();
    let resumed = model.acquire(peer, tab).unwrap();
    assert_eq!(model.resolve_runtime(resumed), Ok(&bound));
    model.disconnect(peer);
    assert_eq!(
        model.authorize_runtime(resumed, &bound),
        Err(BrowserError::StaleLease)
    );
}

#[test]
fn human_input_waits_for_every_issued_command_and_ignores_duplicate_completion() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let bound = attach(&mut model, tab, "target");
    let lease = model.acquire(owner, tab).unwrap();
    assert_eq!(
        model.authorize_human_input(&bound),
        Err(BrowserError::HumanControlRequired)
    );
    let first = model.begin_runtime_command(lease, &bound).unwrap();
    let second = model.begin_runtime_command(lease, &bound).unwrap();
    model.take_control(tab).unwrap();
    assert_eq!(
        model.begin_runtime_command(lease, &bound),
        Err(BrowserError::StaleLease)
    );
    assert_eq!(
        model.authorize_human_input(&bound),
        Err(BrowserError::RuntimeDraining)
    );
    assert!(model.finish_runtime_command(first.clone()));
    assert!(!model.finish_runtime_command(first));
    assert!(!model.runtime_is_drained(tab));
    assert_eq!(
        model.authorize_human_input(&bound),
        Err(BrowserError::RuntimeDraining)
    );
    assert!(model.finish_runtime_command(second));
    assert!(model.runtime_is_drained(tab));
    assert_eq!(model.authorize_human_input(&bound), Ok(()));
}

#[test]
fn denied_commands_cannot_pin_another_projects_drain_barrier() {
    let mut model = BrowserModel::default();
    let a = session(&mut model, 1, 1);
    let b = session(&mut model, 2, 2);
    let first = model.open_tab(a, "about:blank").unwrap();
    let second = model.open_tab(b, "about:blank").unwrap();
    let first_binding = attach(&mut model, first, "first");
    let second_binding = attach(&mut model, second, "second");
    let lease = model.acquire(a, first).unwrap();
    assert_eq!(
        model.begin_runtime_command(lease, &second_binding),
        Err(BrowserError::StaleRuntime)
    );
    assert!(model.runtime_is_drained(first));
    assert!(model.runtime_is_drained(second));
    model.disconnect(a);
    assert_eq!(
        model.begin_runtime_command(lease, &first_binding),
        Err(BrowserError::StaleLease)
    );
    assert!(model.runtime_is_drained(first));
}

#[test]
fn returning_control_early_cannot_start_a_new_lease_before_drain() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let bound = attach(&mut model, tab, "target");
    let lease = model.acquire(owner, tab).unwrap();
    let command = model.begin_runtime_command(lease, &bound).unwrap();
    model.take_control(tab).unwrap();
    model.return_control(tab).unwrap();
    assert_eq!(
        model.acquire(owner, tab),
        Err(BrowserError::RuntimeDraining)
    );
    assert_eq!(
        model.authorize_human_input(&bound),
        Err(BrowserError::HumanControlRequired)
    );
    assert!(model.finish_runtime_command(command));
    let next = model.acquire(owner, tab).unwrap();
    assert_eq!(model.authorize_runtime(next, &bound), Ok(()));
}

#[test]
fn release_disconnect_and_revocation_do_not_erase_native_work() {
    enum End {
        Release,
        Disconnect,
        Revoke,
    }
    for end in [End::Release, End::Disconnect, End::Revoke] {
        let mut model = BrowserModel::default();
        let owner = session(&mut model, 1, 1);
        let peer = session(&mut model, 1, 2);
        let tab = model.open_tab(owner, "about:blank").unwrap();
        let bound = attach(&mut model, tab, "target");
        model.grant_access(tab, peer).unwrap();
        let lease = model.acquire(peer, tab).unwrap();
        let command = model.begin_runtime_command(lease, &bound).unwrap();
        match end {
            End::Release => model.release(lease).unwrap(),
            End::Disconnect => model.disconnect(peer),
            End::Revoke => model.revoke_access(tab, peer).unwrap(),
        }
        assert_eq!(
            model.acquire(owner, tab),
            Err(BrowserError::RuntimeDraining)
        );
        assert!(model.finish_runtime_command(command));
        assert!(model.acquire(owner, tab).is_ok());
    }
}

#[test]
fn moving_a_tab_cannot_recreate_its_runtime_while_old_work_is_pending() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let destination = session(&mut model, 2, 2);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let bound = attach(&mut model, tab, "target");
    let lease = model.acquire(owner, tab).unwrap();
    let command = model.begin_runtime_command(lease, &bound).unwrap();
    model.move_tab_as_user(tab, destination).unwrap();
    assert!(!model.runtime_is_drained(tab));
    assert_eq!(
        model.prepare_runtime(tab),
        Err(BrowserError::RuntimeDraining)
    );
    assert_eq!(
        model.acquire(destination, tab),
        Err(BrowserError::RuntimeDraining)
    );
    assert!(model.finish_runtime_command(command));
    assert!(model.prepare_runtime(tab).is_ok());
}

#[test]
fn closed_tabs_and_deleted_projects_keep_retired_targets_reserved_until_completion() {
    for delete_project in [false, true] {
        let mut model = BrowserModel::default();
        let owner = session(&mut model, 1, 1);
        let other = session(&mut model, 2, 2);
        let tab = model.open_tab(owner, "about:blank").unwrap();
        let replacement = model.open_tab(other, "about:blank").unwrap();
        let bound = attach(&mut model, tab, "retired-target");
        let lease = model.acquire(owner, tab).unwrap();
        let command = model.begin_runtime_command(lease, &bound).unwrap();
        if delete_project {
            model.remove_project(ProjectId::new(1).unwrap());
        } else {
            model.close_tab_as_user(tab).unwrap();
        }
        let pending = model.prepare_runtime(replacement).unwrap();
        assert!(!model.runtime_is_drained(tab));
        assert_eq!(
            model.bind_runtime(pending, "retired-target"),
            Err(BrowserError::DuplicateTarget)
        );
        assert!(model.finish_runtime_command(command));
        assert!(model.runtime_is_drained(tab));
        assert!(model.bind_runtime(pending, "retired-target").is_ok());
    }
}

#[test]
fn stale_acknowledgement_cannot_complete_work_on_a_replacement_controller() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let old = attach(&mut model, tab, "reused");
    let lease = model.acquire(owner, tab).unwrap();
    let command = model.begin_runtime_command(lease, &old).unwrap();
    assert!(model.detach_runtime(&old));
    assert_eq!(
        model.prepare_runtime(tab),
        Err(BrowserError::RuntimeDraining)
    );
    assert!(model.finish_runtime_command(command.clone()));
    let current = attach(&mut model, tab, "reused");
    let lease = model.acquire(owner, tab).unwrap();
    let current_command = model.begin_runtime_command(lease, &current).unwrap();
    assert!(!model.finish_runtime_command(command));
    assert!(!model.runtime_is_drained(tab));
    assert!(model.finish_runtime_command(current_command));
}

#[test]
fn restored_model_does_not_accept_acknowledgements_from_a_previous_runtime() {
    let mut model = BrowserModel::default();
    let owner = session(&mut model, 1, 1);
    let tab = model.open_tab(owner, "about:blank").unwrap();
    let bound = attach(&mut model, tab, "target");
    let lease = model.acquire(owner, tab).unwrap();
    let old_command = model.begin_runtime_command(lease, &bound).unwrap();
    let mut restored = BrowserModel::restore(model.snapshot()).unwrap();
    let current = attach(&mut restored, tab, "target");
    let lease = restored.acquire(owner, tab).unwrap();
    let command = restored.begin_runtime_command(lease, &current).unwrap();
    assert!(!restored.finish_runtime_command(old_command.clone()));
    assert!(!restored.runtime_is_drained(tab));
    assert!(restored.finish_runtime_command(command));
    assert!(model.finish_runtime_command(old_command));
}

proptest! {
    #![proptest_config(Config { cases: 64, rng_seed: RngSeed::Fixed(20261201), failure_persistence: None, ..Config::default() })]
    #[test]
    fn obsolete_generations_never_regain_access_when_target_id_is_reused(replacements in 1usize..16) {
        let mut model = BrowserModel::default();
        let owner = session(&mut model, 1, 1);
        let tab = model.open_tab(owner, "about:blank").unwrap();
        let mut binding = attach(&mut model, tab, "reused");
        let mut lease = model.acquire(owner, tab).unwrap();
        let mut stale = Vec::new();
        for _ in 0..replacements {
            prop_assert!(model.detach_runtime(&binding));
            stale.push((lease, binding));
            binding = attach(&mut model, tab, "reused");
            lease = model.acquire(owner, tab).unwrap();
            for (old_lease, old_binding) in &stale {
                prop_assert_eq!(model.authorize_runtime(*old_lease, &binding), Err(BrowserError::StaleLease));
                prop_assert_eq!(model.authorize_runtime(lease, old_binding), Err(BrowserError::StaleRuntime));
                prop_assert!(!model.detach_runtime(old_binding));
            }
            prop_assert_eq!(model.authorize_runtime(lease, &binding), Ok(()));
        }
    }

    #[test]
    fn drain_requires_all_unique_completions_in_any_order(priorities in proptest::collection::vec(any::<u8>(), 1..20)) {
        let mut model = BrowserModel::default();
        let owner = session(&mut model, 1, 1);
        let tab = model.open_tab(owner, "about:blank").unwrap();
        let bound = attach(&mut model, tab, "target");
        let lease = model.acquire(owner, tab).unwrap();
        let mut commands = priorities.into_iter().enumerate().map(|(index, priority)| (priority, index, model.begin_runtime_command(lease, &bound).unwrap())).collect::<Vec<_>>();
        commands.sort_by_key(|(priority, index, _)| (*priority, *index));
        let count = commands.len();
        model.take_control(tab).unwrap();
        for (index, (_, _, command)) in commands.into_iter().enumerate() {
            prop_assert_eq!(model.authorize_human_input(&bound), Err(BrowserError::RuntimeDraining));
            prop_assert!(model.finish_runtime_command(command.clone()));
            prop_assert!(!model.finish_runtime_command(command));
            prop_assert_eq!(model.runtime_is_drained(tab), index + 1 == count);
        }
        prop_assert_eq!(model.authorize_human_input(&bound), Ok(()));
    }
}
