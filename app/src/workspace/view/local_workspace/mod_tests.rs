use super::{
    TabActivationRoute, branch_from_head, can_activate_tab_in_selected_project,
    contiguous_tab_order, drag_target_index, first_unassigned_tab, keycaps_from_display,
    open_neighbor_tab, preferred_open_project_tab, renders_beside_tab_content,
    should_render_empty_organization_state, should_render_project_sidebar, tab_activation_route,
    tab_after_close, tabs_share_project,
};
use crate::local_workspace::model::WorkspaceModel;
use crate::workspace::header_toolbar_item::HeaderToolbarItemKind;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::vec2f;

#[test]
fn empty_project_does_not_expose_an_unassigned_open_terminal() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let empty_project = model
        .add_project(organization, "Vazio", r"C:\vazio")
        .unwrap();
    let other_project = model
        .add_project(organization, "Outro", r"C:\outro")
        .unwrap();
    let other_tab = model.ensure_tab_identity("other-tab").unwrap();
    model.assign_tab(other_project, other_tab).unwrap();

    assert_eq!(
        preferred_open_project_tab(&model, empty_project, &["other-tab".to_owned()]),
        None
    );
    assert_eq!(
        preferred_open_project_tab(&model, other_project, &["other-tab".to_owned()]),
        Some(other_tab)
    );
    model.set_active_tab(other_project, None).unwrap();
    assert_eq!(
        preferred_open_project_tab(&model, other_project, &["other-tab".to_owned()]),
        Some(other_tab)
    );
    assert_eq!(preferred_open_project_tab(&model, other_project, &[]), None);
}

#[test]
fn project_navigation_rejects_foreign_and_unassigned_tabs() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let first = model
        .add_project(organization, "Primeiro", r"C:\primeiro")
        .unwrap();
    let second = model
        .add_project(organization, "Segundo", r"C:\segundo")
        .unwrap();
    let first_tab = model.ensure_tab_identity("first-tab").unwrap();
    let second_tab = model.ensure_tab_identity("second-tab").unwrap();
    model.ensure_tab_identity("unassigned-tab").unwrap();
    model.assign_tab(first, first_tab).unwrap();
    model.assign_tab(second, second_tab).unwrap();

    assert!(can_activate_tab_in_selected_project(
        &model,
        Some(first),
        "first-tab"
    ));
    assert!(!can_activate_tab_in_selected_project(
        &model,
        Some(first),
        "second-tab"
    ));
    assert!(!can_activate_tab_in_selected_project(
        &model,
        Some(first),
        "unassigned-tab"
    ));
    assert!(can_activate_tab_in_selected_project(
        &model,
        None,
        "unassigned-tab"
    ));
}

#[test]
fn tab_activation_routes_to_its_project_and_keeps_the_view_for_unassigned_tabs() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let first = model
        .add_project(organization, "Primeiro", r"C:\primeiro")
        .unwrap();
    let second = model
        .add_project(organization, "Segundo", r"C:\segundo")
        .unwrap();
    let first_tab = model.ensure_tab_identity("first-tab").unwrap();
    let second_tab = model.ensure_tab_identity("second-tab").unwrap();
    model.ensure_tab_identity("unassigned-tab").unwrap();
    model.assign_tab(first, first_tab).unwrap();
    model.assign_tab(second, second_tab).unwrap();
    model.select_project(first).unwrap();

    assert_eq!(
        tab_activation_route(&model, "first-tab"),
        TabActivationRoute::KeepSelection
    );
    assert_eq!(
        tab_activation_route(&model, "second-tab"),
        TabActivationRoute::Project {
            organization_id: organization,
            project_id: second,
        }
    );
    assert_eq!(
        tab_activation_route(&model, "unassigned-tab"),
        TabActivationRoute::KeepSelection
    );
    model.select_organization(organization).unwrap();
    assert_eq!(
        tab_activation_route(&model, "unassigned-tab"),
        TabActivationRoute::KeepSelection
    );
}

#[test]
fn project_sidebar_is_visible_only_after_selecting_an_organization() {
    let mut model = WorkspaceModel::new();
    assert!(!should_render_project_sidebar(&model));

    let organization = model.add_organization("Equipe").unwrap();
    model.select_organization(organization).unwrap();

    assert!(should_render_project_sidebar(&model));
}

#[test]
fn empty_organization_uses_project_empty_state_instead_of_home() {
    let mut model = WorkspaceModel::new();
    assert!(!should_render_empty_organization_state(&model));

    let organization = model.add_organization("Equipe").unwrap();
    model.select_organization(organization).unwrap();
    assert!(should_render_empty_organization_state(&model));

    let project = model
        .add_project(organization, "Projeto", r"C:\\projeto")
        .unwrap();
    model.select_project(project).unwrap();
    assert!(!should_render_empty_organization_state(&model));
}

#[test]
fn branch_from_head_reads_symbolic_and_detached_heads() {
    assert_eq!(
        branch_from_head("ref: refs/heads/feat/checkout\n").as_deref(),
        Some("feat/checkout")
    );
    assert_eq!(
        branch_from_head("4f2c9e1d0b7a6c5e4d3c2b1a0f9e8d7c6b5a4f3e\n").as_deref(),
        Some("4f2c9e1")
    );
    assert_eq!(branch_from_head("  \n"), None);
}

#[test]
fn keycaps_split_mac_symbols_and_spaced_labels() {
    assert_eq!(keycaps_from_display("⌘T"), vec!["⌘", "T"]);
    assert_eq!(keycaps_from_display("⇧⌘T"), vec!["⇧", "⌘", "T"]);
    assert_eq!(
        keycaps_from_display("Ctrl Shift T"),
        vec!["Ctrl", "Shift", "T"]
    );
}

fn row(y: f32) -> Option<RectF> {
    Some(RectF::new(vec2f(0., y), vec2f(100., 40.)))
}

#[test]
fn dragged_item_moves_once_its_center_crosses_a_neighbor_midpoint() {
    let rects = [row(0.), row(40.), row(80.), row(120.)];

    // Center at 55: short of the next row's midpoint (100).
    assert_eq!(
        drag_target_index(
            1,
            RectF::new(vec2f(0., 35.), vec2f(100., 40.)),
            &rects,
            true
        ),
        1
    );
    // Center at 105: past row 2's midpoint.
    assert_eq!(
        drag_target_index(
            1,
            RectF::new(vec2f(0., 85.), vec2f(100., 40.)),
            &rects,
            true
        ),
        2
    );
    // A fast drag past several rows jumps straight to the last one crossed.
    assert_eq!(
        drag_target_index(
            0,
            RectF::new(vec2f(0., 125.), vec2f(100., 40.)),
            &rects,
            true
        ),
        3
    );
    assert_eq!(
        drag_target_index(
            3,
            RectF::new(vec2f(0., -5.), vec2f(100., 40.)),
            &rects,
            true
        ),
        0
    );
}

#[test]
fn drag_target_skips_items_that_are_not_on_screen() {
    let rects = [
        Some(RectF::new(vec2f(0., 0.), vec2f(80., 26.))),
        None,
        Some(RectF::new(vec2f(84., 0.), vec2f(80., 26.))),
    ];

    assert_eq!(
        drag_target_index(
            0,
            RectF::new(vec2f(90., 0.), vec2f(80., 26.)),
            &rects,
            false
        ),
        2
    );
    assert_eq!(
        drag_target_index(
            0,
            RectF::new(vec2f(20., 0.), vec2f(80., 26.)),
            &rects,
            false
        ),
        0
    );
}

#[test]
fn closing_a_tab_lands_on_a_neighbor_of_the_same_project() {
    // Tabs left after closing index 1: [project A, project B, project A].
    let in_project_a = |index: usize| index == 0 || index == 2;

    // The tab now at the closed index belongs to another project, so the next own tab wins.
    assert_eq!(tab_after_close(1, 3, in_project_a), Some(2));
    // Closing the last tab falls back to the nearest own tab before it.
    assert_eq!(tab_after_close(3, 3, |index| index == 0), Some(0));
    assert_eq!(tab_after_close(1, 3, |_| false), None);
}

#[test]
fn leaving_settings_lands_on_a_tab_outside_every_project() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("parity").unwrap();
    let project = model
        .add_project(organization, "Projeto", r"C:\projeto")
        .unwrap();
    let project_tab = model.ensure_tab_identity("project-tab").unwrap();
    model.assign_tab(project, project_tab).unwrap();
    model.select_organization(organization).unwrap();
    let tabs = [
        "project-tab".to_owned(),
        "settings-tab".to_owned(),
        "stand-in-tab".to_owned(),
    ];
    let is_settings = |index: usize| index == 1;

    // Settings and project tabs are skipped: activating either would cover the empty state or
    // move the selection to the project.
    assert_eq!(first_unassigned_tab(&model, &tabs, is_settings), Some(2));
    assert_eq!(
        tab_activation_route(&model, &tabs[2]),
        TabActivationRoute::KeepSelection
    );
    // Without such a tab the caller adds the stand-in.
    assert_eq!(first_unassigned_tab(&model, &tabs[..2], is_settings), None);
}

#[test]
fn every_side_panel_except_tabs_renders_beside_tab_content() {
    for item in HeaderToolbarItemKind::all_items() {
        let expected = item != HeaderToolbarItemKind::TabsPanel;
        assert_eq!(renders_beside_tab_content(&item), expected, "{item:?}");
    }
}

#[test]
fn tabs_share_a_project_only_with_the_same_owner() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let first = model.add_project(organization, "A", r"C:\a").unwrap();
    let second = model.add_project(organization, "B", r"C:\b").unwrap();
    for (project, identity) in [(first, "a1"), (first, "a2"), (second, "b1")] {
        let tab_id = model.ensure_tab_identity(identity).unwrap();
        model.assign_tab(project, tab_id).unwrap();
    }

    assert!(tabs_share_project(&model, "a1", "a2"));
    assert!(!tabs_share_project(&model, "a1", "b1"));
    assert!(!tabs_share_project(&model, "a1", "unassigned"));
    assert!(tabs_share_project(&model, "unassigned", "other-unassigned"));
}

#[test]
fn moving_a_tab_skips_neighbors_open_in_other_windows() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let project = model.add_project(organization, "A", r"C:\a").unwrap();
    let ids: Vec<_> = ["here", "elsewhere", "last"]
        .into_iter()
        .map(|identity| {
            let tab_id = model.ensure_tab_identity(identity).unwrap();
            model.assign_tab(project, tab_id).unwrap();
            tab_id
        })
        .collect();
    let open = ["here".to_owned(), "last".to_owned()];

    assert_eq!(open_neighbor_tab(&model, ids[0], 1, &open), Some(2));
    assert_eq!(open_neighbor_tab(&model, ids[2], -1, &open), Some(0));
    assert_eq!(open_neighbor_tab(&model, ids[0], -1, &open), None);
    assert_eq!(open_neighbor_tab(&model, ids[0], 1, &open[..1]), None);
}

#[test]
fn reordering_keeps_groups_together_and_pinned_tabs_first() {
    // A tab dropped between two members lands after the group.
    assert_eq!(
        contiguous_tab_order(&[(false, Some('g')), (false, None), (false, Some('g'))]),
        vec![0, 2, 1]
    );
    assert_eq!(
        contiguous_tab_order(&[(false, None::<char>), (true, None), (false, None)]),
        vec![1, 0, 2]
    );
    assert_eq!(
        contiguous_tab_order(&[(true, None), (false, Some('g')), (false, Some('g'))]),
        vec![0, 1, 2]
    );
}
