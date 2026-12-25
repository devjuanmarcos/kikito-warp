use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

fn owner(project: u64, terminal: u128) -> SessionOwner {
    SessionOwner {
        project_id: ProjectId::new(project).unwrap(),
        terminal_session_id: Some(Uuid::from_u128(terminal)),
    }
}

#[test]
fn terminal_identity_selects_the_same_group_without_following_focus() {
    let mut model = BrowserModel::default();
    let first = model.ensure_session(owner(1, 1)).unwrap();
    let second = model.ensure_session(owner(1, 2)).unwrap();
    assert_ne!(first, second);
    assert_eq!(model.ensure_session(owner(1, 1)).unwrap(), first);
    assert_ne!(model.ensure_session(owner(2, 1)).unwrap(), first);
}

#[test]
fn four_agents_cannot_discover_or_control_each_others_pages() {
    let mut model = BrowserModel::default();
    let agents = [
        model.ensure_session(owner(1, 1)).unwrap(),
        model.ensure_session(owner(1, 2)).unwrap(),
        model.ensure_session(owner(2, 3)).unwrap(),
        model.ensure_session(owner(3, 4)).unwrap(),
    ];
    let tabs = agents.map(|session| model.open_tab(session, "https://example.com").unwrap());
    for (index, session) in agents.iter().enumerate() {
        assert_eq!(
            model
                .visible_tabs(*session)
                .unwrap()
                .iter()
                .map(|tab| tab.id)
                .collect::<Vec<_>>(),
            vec![tabs[index]]
        );
        for (other_index, tab) in tabs.iter().enumerate() {
            if other_index != index {
                assert_eq!(
                    model.acquire(*session, *tab),
                    Err(BrowserError::AccessDenied)
                );
            }
        }
    }
}

#[test]
fn sharing_a_page_does_not_allow_two_writers() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(1, 2)).unwrap();
    let tab = model.open_tab(a, "https://example.com").unwrap();
    model.grant_access(tab, b).unwrap();
    let lease = model.acquire(a, tab).unwrap();
    assert_eq!(model.visible_tabs(b).unwrap()[0].id, tab);
    assert_eq!(model.acquire(b, tab), Err(BrowserError::Busy));
    model.release(lease).unwrap();
    let replacement = model.acquire(b, tab).unwrap();
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
    assert_eq!(model.authorize(replacement), Ok(()));
}

#[test]
fn human_takeover_revokes_queued_agent_commands_until_returned() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com").unwrap();
    let lease = model.acquire(session, tab).unwrap();
    model.take_control(tab).unwrap();
    assert_eq!(
        model.navigate(lease, "https://example.com/stale"),
        Err(BrowserError::StaleLease)
    );
    assert_eq!(model.acquire(session, tab), Err(BrowserError::HumanControl));
    model.return_control(tab).unwrap();
    let replacement = model.acquire(session, tab).unwrap();
    assert_ne!(replacement, lease);
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
}

#[test]
fn disconnect_keeps_pages_and_other_agents_leases() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(2, 2)).unwrap();
    let a_tab = model.open_tab(a, "https://example.com/a").unwrap();
    let b_tab = model.open_tab(b, "https://example.com/b").unwrap();
    let a_lease = model.acquire(a, a_tab).unwrap();
    let b_lease = model.acquire(b, b_tab).unwrap();
    model.disconnect(a);
    assert_eq!(model.authorize(a_lease), Err(BrowserError::StaleLease));
    assert_eq!(model.authorize(b_lease), Ok(()));
    assert_eq!(model.session(a).unwrap().tabs[0].id, a_tab);
}

#[test]
fn revoking_a_shared_page_revokes_its_active_writer() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(1, 2)).unwrap();
    let tab = model.open_tab(a, "https://example.com").unwrap();
    model.grant_access(tab, b).unwrap();
    let lease = model.acquire(b, tab).unwrap();
    model.revoke_access(tab, b).unwrap();
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
    assert!(model.visible_tabs(b).unwrap().is_empty());
}

#[test]
fn cross_project_sharing_is_rejected() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(2, 2)).unwrap();
    let tab = model.open_tab(a, "https://example.com").unwrap();
    assert_eq!(model.grant_access(tab, b), Err(BrowserError::AccessDenied));
}

#[test]
fn closing_a_page_revokes_its_lease_and_selects_a_remaining_page() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let first = model.open_tab(session, "https://example.com/a").unwrap();
    let second = model.open_tab(session, "https://example.com/b").unwrap();
    let lease = model.acquire(session, first).unwrap();
    model.close_tab(lease).unwrap();
    assert_eq!(model.session(session).unwrap().selected_tab, Some(second));
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
}

#[test]
fn restore_preserves_metadata_but_not_permissions_or_leases() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(1, 2)).unwrap();
    let tab = model.open_tab(a, "https://example.com").unwrap();
    model.grant_access(tab, b).unwrap();
    let lease = model.acquire(b, tab).unwrap();
    let serialized = serde_json::to_string(&model.snapshot()).unwrap();
    let mut restored = BrowserModel::restore(serde_json::from_str(&serialized).unwrap()).unwrap();
    assert_eq!(restored.snapshot(), model.snapshot());
    assert_eq!(restored.authorize(lease), Err(BrowserError::StaleLease));
    assert!(restored.visible_tabs(b).unwrap().is_empty());
    assert_eq!(restored.ensure_session(owner(1, 1)).unwrap(), a);
    assert_eq!(restored.acquire(b, tab), Err(BrowserError::AccessDenied));
}

#[test]
fn restore_rejects_duplicate_page_ids_across_sessions() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(2, 2)).unwrap();
    model.open_tab(a, "https://example.com/a").unwrap();
    model.open_tab(b, "https://example.com/b").unwrap();
    let mut snapshot = model.snapshot();
    let id = snapshot.sessions[0].tabs[0].id;
    snapshot.sessions[1].tabs[0].id = id;
    snapshot.sessions[1].selected_tab = Some(id);
    assert!(matches!(
        BrowserModel::restore(snapshot),
        Err(BrowserError::InvalidSnapshot)
    ));
}

#[test]
fn remove_project_does_not_remove_other_projects_pages() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(2, 2)).unwrap();
    let a_tab = model.open_tab(a, "https://example.com/a").unwrap();
    let b_tab = model.open_tab(b, "https://example.com/b").unwrap();
    let b_lease = model.acquire(b, b_tab).unwrap();
    assert_eq!(
        model.remove_project(ProjectId::new(1).unwrap()),
        vec![a_tab]
    );
    assert_eq!(model.session(a).err(), Some(BrowserError::MissingSession));
    assert_eq!(model.authorize(b_lease), Ok(()));
    assert_eq!(model.session(b).unwrap().tabs[0].id, b_tab);
}

#[test]
fn unsafe_navigation_schemes_do_not_change_page_metadata() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com").unwrap();
    let lease = model.acquire(session, tab).unwrap();
    assert_eq!(
        model.navigate(lease, "javascript:alert(1)"),
        Err(BrowserError::InvalidUrl)
    );
    assert_eq!(
        model.session(session).unwrap().tabs[0].url.as_str(),
        "https://example.com/"
    );
}

#[test]
fn nil_terminal_identity_cannot_create_a_group() {
    let mut model = BrowserModel::default();
    assert_eq!(
        model.ensure_session(owner(1, 0)),
        Err(BrowserError::InvalidOwner)
    );
    assert!(model.snapshot().sessions.is_empty());
}

#[test]
fn manual_browsing_has_its_own_stable_group() {
    let mut model = BrowserModel::default();
    let manual = SessionOwner {
        project_id: ProjectId::new(1).unwrap(),
        terminal_session_id: None,
    };
    let group = model.ensure_session(manual).unwrap();
    let agent = model.ensure_session(owner(1, 1)).unwrap();
    assert_ne!(group, agent);
    assert_eq!(model.ensure_session(manual).unwrap(), group);
}

#[test]
fn restore_rejects_corrupt_zoom_values() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    model.open_tab(session, "https://example.com").unwrap();
    for zoom in [0., 0.249, 5.001, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut snapshot = model.snapshot();
        snapshot.sessions[0].tabs[0].zoom = zoom;
        assert!(
            matches!(
                BrowserModel::restore(snapshot),
                Err(BrowserError::InvalidSnapshot)
            ),
            "zoom: {zoom}"
        );
    }
}

#[test]
fn restore_rejects_duplicate_owners_even_with_distinct_group_ids() {
    let mut model = BrowserModel::default();
    model.ensure_session(owner(1, 1)).unwrap();
    let mut snapshot = model.snapshot();
    let mut duplicate = snapshot.sessions[0].clone();
    duplicate.id = BrowserSessionId(Uuid::from_u128(99));
    snapshot.sessions.push(duplicate);
    assert!(matches!(
        BrowserModel::restore(snapshot),
        Err(BrowserError::InvalidSnapshot)
    ));
}

#[test]
fn restore_rejects_an_unknown_version() {
    let snapshot = BrowserSnapshot {
        version: 2,
        sessions: Vec::new(),
    };
    assert!(matches!(
        BrowserModel::restore(snapshot),
        Err(BrowserError::InvalidSnapshot)
    ));
}

#[test]
fn document_metadata_tab_order_and_selection_survive_restoration() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let first = model
        .open_tab(session, "https://example.com/first")
        .unwrap();
    let second = model.open_tab(session, "about:blank").unwrap();
    model
        .update_document(
            second,
            "https://example.com/committed#section",
            "Title after redirect".into(),
        )
        .unwrap();
    model.set_pinned(second, true).unwrap();
    model.set_zoom(second, 1.5).unwrap();
    model.select_tab(session, first).unwrap();
    model.reorder_tabs(session, &[second, first]).unwrap();
    let restored = BrowserModel::restore(model.snapshot()).unwrap();
    let group = restored.session(session).unwrap();
    assert_eq!(group.selected_tab, Some(first));
    assert_eq!(
        group.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
        vec![second, first]
    );
    assert_eq!(
        group.tabs[0].url.as_str(),
        "https://example.com/committed#section"
    );
    assert_eq!(group.tabs[0].title, "Title after redirect");
    assert!(group.tabs[0].pinned);
    assert_eq!(group.tabs[0].zoom, 1.5);
}

#[test]
fn incomplete_duplicate_and_foreign_tab_orders_leave_metadata_unchanged() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let other = model.ensure_session(owner(2, 2)).unwrap();
    let first = model
        .open_tab(session, "https://example.com/first")
        .unwrap();
    let second = model
        .open_tab(session, "https://example.com/second")
        .unwrap();
    let foreign = model
        .open_tab(other, "https://example.com/foreign")
        .unwrap();
    let before = model.snapshot();
    for order in [
        vec![],
        vec![first],
        vec![first, first],
        vec![first, foreign],
        vec![first, second, foreign],
    ] {
        assert_eq!(
            model.reorder_tabs(session, &order),
            Err(BrowserError::InvalidTabOrder)
        );
        assert_eq!(model.snapshot(), before);
    }
}

#[test]
fn shared_access_does_not_change_which_group_owns_the_selected_tab() {
    let mut model = BrowserModel::default();
    let first = model.ensure_session(owner(1, 1)).unwrap();
    let second = model.ensure_session(owner(1, 2)).unwrap();
    let tab = model.open_tab(first, "https://example.com/").unwrap();
    model.grant_access(tab, second).unwrap();
    let before = model.snapshot();
    assert_eq!(
        model.select_tab(second, tab),
        Err(BrowserError::AccessDenied)
    );
    assert_eq!(model.snapshot(), before);
}

#[test]
fn moving_a_tab_revokes_old_agents_and_preserves_both_group_selections() {
    let mut model = BrowserModel::default();
    let source = model.ensure_session(owner(1, 1)).unwrap();
    let peer = model.ensure_session(owner(1, 2)).unwrap();
    let destination = model.ensure_session(owner(2, 3)).unwrap();
    let moved = model.open_tab(source, "https://example.com/moved").unwrap();
    let remaining = model
        .open_tab(source, "https://example.com/remaining")
        .unwrap();
    let existing = model
        .open_tab(destination, "https://example.com/existing")
        .unwrap();
    model.grant_access(moved, peer).unwrap();
    let lease = model.acquire(peer, moved).unwrap();
    model.move_tab_as_user(moved, destination).unwrap();
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
    assert_eq!(
        model.acquire(source, moved),
        Err(BrowserError::AccessDenied)
    );
    assert_eq!(model.acquire(peer, moved), Err(BrowserError::AccessDenied));
    assert!(model.visible_tabs(peer).unwrap().is_empty());
    assert_eq!(model.session(source).unwrap().selected_tab, Some(remaining));
    assert_eq!(
        model.session(destination).unwrap().selected_tab,
        Some(existing)
    );
    assert_eq!(model.session(destination).unwrap().tabs[1].id, moved);
    assert!(model.acquire(destination, moved).is_ok());
    assert!(BrowserModel::restore(model.snapshot()).is_ok());
}

#[test]
fn same_group_move_preserves_lease_and_failed_move_preserves_metadata() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com/").unwrap();
    let lease = model.acquire(session, tab).unwrap();
    let before = model.snapshot();
    model.move_tab_as_user(tab, session).unwrap();
    assert_eq!(model.authorize(lease), Ok(()));
    assert_eq!(
        model.move_tab_as_user(tab, BrowserSessionId(Uuid::new_v4())),
        Err(BrowserError::MissingSession)
    );
    assert_eq!(model.snapshot(), before);
}

#[test]
fn invalid_native_events_and_zoom_cannot_make_the_model_unrestorable() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com/").unwrap();
    for zoom in [0.25, 5.] {
        model.set_zoom(tab, zoom).unwrap();
        assert!(BrowserModel::restore(model.snapshot()).is_ok());
    }
    let before = model.snapshot();
    for zoom in [0., 0.249, 5.001, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(model.set_zoom(tab, zoom), Err(BrowserError::InvalidZoom));
        assert_eq!(model.snapshot(), before);
    }
    assert_eq!(
        model.update_document(tab, "javascript:alert(1)", "Rejected".into()),
        Err(BrowserError::InvalidUrl)
    );
    assert_eq!(model.snapshot(), before);
    model.close_tab_as_user(tab).unwrap();
    let closed = model.snapshot();
    assert_eq!(
        model.update_document(tab, "https://example.com/late", "Late event".into()),
        Err(BrowserError::MissingTab)
    );
    assert_eq!(model.snapshot(), closed);
}

#[test]
fn moving_a_human_controlled_tab_into_an_empty_group_keeps_automation_paused() {
    let mut model = BrowserModel::default();
    let source = model.ensure_session(owner(1, 1)).unwrap();
    let destination = model.ensure_session(owner(2, 2)).unwrap();
    let tab = model.open_tab(source, "https://example.com/").unwrap();
    model.take_control(tab).unwrap();
    model.move_tab_as_user(tab, destination).unwrap();
    assert_eq!(model.session(source).unwrap().selected_tab, None);
    assert_eq!(model.session(destination).unwrap().selected_tab, Some(tab));
    assert_eq!(
        model.acquire(destination, tab),
        Err(BrowserError::HumanControl)
    );
    model.return_control(tab).unwrap();
    assert!(model.acquire(destination, tab).is_ok());
}

proptest! {
    #![proptest_config(Config { cases: 64, rng_seed: RngSeed::Fixed(20261130), ..Config::default() })]

    #[test]
    fn generated_tab_reorders_preserve_selection_and_active_lease(keys in prop::collection::vec(any::<u32>(), 1..24)) {
        let mut model = BrowserModel::default();
        let session = model.ensure_session(owner(1, 1)).unwrap();
        let tabs = (0..keys.len()).map(|index| model.open_tab(session, &format!("https://example.com/{index}")).unwrap()).collect::<Vec<_>>();
        let selected = *tabs.last().unwrap();
        model.select_tab(session, selected).unwrap();
        let lease = model.acquire(session, selected).unwrap();
        let mut indices = (0..keys.len()).collect::<Vec<_>>();
        indices.sort_by_key(|index| (keys[*index], *index));
        let order = indices.into_iter().map(|index| tabs[index]).collect::<Vec<_>>();
        model.reorder_tabs(session, &order).unwrap();
        prop_assert_eq!(model.session(session).unwrap().tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(), order);
        prop_assert_eq!(model.session(session).unwrap().selected_tab, Some(selected));
        prop_assert_eq!(model.authorize(lease), Ok(()));
        prop_assert!(BrowserModel::restore(model.snapshot()).is_ok());
    }

    #[test]
    fn generated_group_metadata_survives_json_roundtrip(counts in prop::collection::vec(0usize..12, 1..10)) {
        let mut model = BrowserModel::default();
        for (index, count) in counts.into_iter().enumerate() {
            let session = model.ensure_session(owner(1, index as u128 + 1)).unwrap();
            for page in 0..count {
                model.open_tab(session, &format!("https://example.com/{index}/{page}?a=1#test")).unwrap();
            }
            prop_assert_eq!(model.session(session).unwrap().tabs.len(), count);
        }
        let snapshot = model.snapshot();
        let encoded = serde_json::to_vec(&snapshot).unwrap();
        let decoded = serde_json::from_slice(&encoded).unwrap();
        let restored = BrowserModel::restore(decoded).unwrap();
        prop_assert_eq!(restored.snapshot(), snapshot);
    }

    #[test]
    fn generated_control_sequences_preserve_exclusive_writing(operations in prop::collection::vec(0u8..6, 1..100)) {
        let mut model = BrowserModel::default();
        let sessions = [model.ensure_session(owner(1, 1)).unwrap(), model.ensure_session(owner(1, 2)).unwrap()];
        let tab = model.open_tab(sessions[0], "https://example.com").unwrap();
        model.grant_access(tab, sessions[1]).unwrap();
        let mut human = false;
        let mut writer = None;
        let mut leases = [None, None];
        for operation in operations {
            match operation {
                0 | 1 => {
                    let actor = usize::from(operation);
                    let result = model.acquire(sessions[actor], tab);
                    if human {
                        prop_assert_eq!(result, Err(BrowserError::HumanControl));
                    } else if writer.is_some() {
                        prop_assert_eq!(result, Err(BrowserError::Busy));
                    } else {
                        leases[actor] = Some(result.unwrap());
                        writer = Some(actor);
                    }
                }
                2 | 3 => {
                    let actor = usize::from(operation - 2);
                    model.disconnect(sessions[actor]);
                    if writer == Some(actor) { writer = None; }
                }
                4 => {
                    model.take_control(tab).unwrap();
                    human = true;
                    writer = None;
                }
                5 => {
                    model.return_control(tab).unwrap();
                    human = false;
                }
                6..=u8::MAX => unreachable!(),
            }
            for (actor, lease) in leases.iter().enumerate() {
                if let Some(lease) = lease {
                    prop_assert_eq!(model.authorize(*lease).is_ok(), writer == Some(actor));
                }
            }
        }
    }
}

fn manual_owner(project: u64) -> SessionOwner {
    SessionOwner {
        project_id: ProjectId::new(project).unwrap(),
        terminal_session_id: None,
    }
}

#[test]
fn sessions_for_project_lists_the_manual_session_first() {
    let mut model = BrowserModel::default();
    let first_terminal = model.ensure_session(owner(1, 1)).unwrap();
    let second_terminal = model.ensure_session(owner(1, 2)).unwrap();
    let manual = model.ensure_session(manual_owner(1)).unwrap();
    let sessions = model.sessions_for_project(ProjectId::new(1).unwrap());
    let ids = sessions
        .iter()
        .map(|session| session.id)
        .collect::<Vec<_>>();
    let mut terminals = vec![first_terminal, second_terminal];
    terminals.sort();
    assert_eq!(ids, [vec![manual], terminals].concat());
    assert_eq!(sessions[0].owner.terminal_session_id, None);
}

#[test]
fn sessions_for_project_isolates_projects() {
    let mut model = BrowserModel::default();
    let project_one = model.ensure_session(owner(1, 1)).unwrap();
    let project_one_manual = model.ensure_session(manual_owner(1)).unwrap();
    let project_two = model.ensure_session(owner(2, 2)).unwrap();
    let ids = |project: u64| {
        model
            .sessions_for_project(ProjectId::new(project).unwrap())
            .iter()
            .map(|session| session.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(1), vec![project_one_manual, project_one]);
    assert_eq!(ids(2), vec![project_two]);
    assert!(ids(3).is_empty());
}

#[test]
fn sessions_for_project_keeps_agents_in_two_terminals_of_one_project() {
    let mut model = BrowserModel::default();
    let a = model.ensure_session(owner(1, 1)).unwrap();
    let b = model.ensure_session(owner(1, 2)).unwrap();
    let a_tab = model.open_tab(a, "https://example.com/a").unwrap();
    let b_tab = model.open_tab(b, "https://example.com/b").unwrap();
    let sessions = model.sessions_for_project(ProjectId::new(1).unwrap());
    assert_eq!(sessions.len(), 2);
    let mut expected = vec![a, b];
    expected.sort();
    assert_eq!(
        sessions
            .iter()
            .map(|session| session.id)
            .collect::<Vec<_>>(),
        expected
    );
    for session in sessions {
        let expected_tab = if session.id == a { a_tab } else { b_tab };
        assert_eq!(
            session.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
            vec![expected_tab]
        );
    }
}

#[test]
fn control_flags_follow_take_control_return_control_and_acquire() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com").unwrap();
    assert!(!model.is_human_controlled(tab));
    assert!(!model.has_agent_lease(tab));

    let lease = model.acquire(session, tab).unwrap();
    assert!(model.has_agent_lease(tab));
    assert!(!model.is_human_controlled(tab));

    model.take_control(tab).unwrap();
    assert!(model.is_human_controlled(tab));
    assert!(!model.has_agent_lease(tab));

    model.return_control(tab).unwrap();
    assert!(!model.is_human_controlled(tab));
    assert!(!model.has_agent_lease(tab));

    let replacement = model.acquire(session, tab).unwrap();
    assert!(model.has_agent_lease(tab));
    model.release(replacement).unwrap();
    assert!(!model.has_agent_lease(tab));
    assert_eq!(model.authorize(lease), Err(BrowserError::StaleLease));
}

#[test]
fn control_flags_are_false_for_unknown_tabs() {
    let mut model = BrowserModel::default();
    let session = model.ensure_session(owner(1, 1)).unwrap();
    let tab = model.open_tab(session, "https://example.com").unwrap();
    model.close_tab_as_user(tab).unwrap();
    assert!(!model.is_human_controlled(tab));
    assert!(!model.has_agent_lease(tab));
}

#[test]
fn snapshots_without_panels_keep_real_pages_and_a_valid_selection() {
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(1).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    let first = model.open_tab(session, "https://first.example/").unwrap();
    let anchor = model.open_tab(session, "about:blank").unwrap();
    let panel = model.open_tab(session, "about:blank").unwrap();
    let navigated = model.open_tab(session, "https://used.example/").unwrap();
    model.select_tab(session, panel).unwrap();
    let panels = HashMap::from([(panel, anchor), (navigated, first)]);

    let saved = model.snapshot().without_panels(&panels);
    let tabs: Vec<_> = saved.sessions[0].tabs.iter().map(|tab| tab.id).collect();
    assert_eq!(tabs, [first, anchor, navigated]);
    assert_eq!(saved.sessions[0].selected_tab, Some(anchor));
    assert!(BrowserModel::restore(saved).is_ok());

    model.close_tab_as_user(anchor).unwrap();
    let saved = model.snapshot().without_panels(&panels);
    assert_eq!(saved.sessions[0].selected_tab, Some(first));
}
