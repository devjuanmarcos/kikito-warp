use super::*;
use crate::local_git::GitDiffComparison;

fn comparison(kind: GitDiffComparison) -> CodeSource {
    CodeSource::GitDiff {
        repository: PathBuf::from("repository"),
        path: PathBuf::from("tracked.txt"),
        comparison: kind,
    }
}

#[test]
fn same_comparison_in_two_windows_keeps_independent_locators_and_close_targets() {
    let mut manager = CodeManager::default();
    let source = comparison(GitDiffComparison::WorkingTree);
    let first_window = WindowId::new();
    let second_window = WindowId::new();
    let first_group = EntityId::new();
    let second_group = EntityId::new();
    let first_pane = PaneId::dummy_pane_id();
    let second_pane = PaneId::dummy_pane_id();
    manager.register_pane(first_group, first_window, first_pane, source.clone());
    manager.register_pane(second_group, second_window, second_pane, source.clone());
    assert_eq!(
        manager
            .locator_for_source(&source, first_window)
            .unwrap()
            .pane_id,
        first_pane
    );
    assert_eq!(
        manager
            .locator_for_source(&source, second_window)
            .unwrap()
            .pane_id,
        second_pane
    );
    manager.deregister_pane(&source, second_pane);
    assert!(manager.locator_for_source(&source, second_window).is_none());
    assert_eq!(
        manager
            .locator_for_source(&source, first_window)
            .unwrap()
            .pane_id,
        first_pane
    );
    manager.deregister_pane(&source, second_pane);
    assert_eq!(
        manager
            .locator_for_source(&source, first_window)
            .unwrap()
            .pane_id,
        first_pane
    );
}

#[test]
fn moving_pane_updates_group_and_window_without_retaining_old_locator() {
    let mut manager = CodeManager::default();
    let source = comparison(GitDiffComparison::Staged);
    let first_window = WindowId::new();
    let second_window = WindowId::new();
    let first_group = EntityId::new();
    let second_group = EntityId::new();
    let pane = PaneId::dummy_pane_id();
    manager.register_pane(first_group, first_window, pane, source.clone());
    manager.register_pane(second_group, first_window, pane, source.clone());
    assert_eq!(
        manager
            .locator_for_source(&source, first_window)
            .unwrap()
            .pane_group_id,
        second_group
    );
    manager.register_pane(second_group, second_window, pane, source.clone());
    assert!(manager.locator_for_source(&source, first_window).is_none());
    let moved = manager.locator_for_source(&source, second_window).unwrap();
    assert_eq!(moved.pane_id, pane);
    assert_eq!(moved.pane_group_id, second_group);
}

#[test]
fn final_close_of_hidden_pane_cannot_unregister_reopened_comparison() {
    let mut manager = CodeManager::default();
    let source = comparison(GitDiffComparison::WorkingTree);
    let window = WindowId::new();
    let group = EntityId::new();
    let old_pane = PaneId::dummy_pane_id();
    let new_pane = PaneId::dummy_pane_id();
    manager.register_pane(group, window, old_pane, source.clone());
    manager.deregister_pane(&source, old_pane);
    manager.register_pane(group, window, new_pane, source.clone());
    manager.deregister_pane(&source, old_pane);
    assert_eq!(
        manager.locator_for_source(&source, window).unwrap().pane_id,
        new_pane
    );
}

#[test]
fn index_worktree_and_editable_file_identities_do_not_alias() {
    let mut manager = CodeManager::default();
    let window = WindowId::new();
    let group = EntityId::new();
    let index = comparison(GitDiffComparison::Staged);
    let worktree = comparison(GitDiffComparison::WorkingTree);
    let path = PathBuf::from("repository/tracked.txt");
    let file = CodeSource::Link {
        path: path.clone(),
        range_start: None,
        range_end: None,
    };
    let index_pane = PaneId::dummy_pane_id();
    let worktree_pane = PaneId::dummy_pane_id();
    let file_pane = PaneId::dummy_pane_id();
    manager.register_pane(group, window, index_pane, index.clone());
    manager.register_pane(group, window, worktree_pane, worktree.clone());
    manager.register_pane(group, window, file_pane, file);
    assert_eq!(
        manager.locator_for_source(&index, window).unwrap().pane_id,
        index_pane
    );
    assert_eq!(
        manager
            .locator_for_source(&worktree, window)
            .unwrap()
            .pane_id,
        worktree_pane
    );
    assert_eq!(
        manager
            .get_locator_for_location_in_tab(group, &LocalOrRemotePath::Local(path))
            .unwrap()
            .pane_id,
        file_pane
    );
    assert!(index.path().is_none());
    assert!(index.location().is_none());
    assert!(!index.is_restorable());
    #[cfg(feature = "local_fs")]
    assert!(!crate::app_state::LeafContents::GitDiff.is_persisted());
}
