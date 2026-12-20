use super::{cycle_scope, effective_behavior, step};
use crate::local_workspace::model::WorkspaceModel;
use crate::settings::CtrlTabBehavior;
use crate::workspace::view::SessionCycleDirection;

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn scope_lists_only_the_selected_projects_open_tabs_in_strip_order() {
    let mut model = WorkspaceModel::new();
    let organization = model.add_organization("Equipe").unwrap();
    let first = model
        .add_project(organization, "Primeiro", r"C:\primeiro")
        .unwrap();
    let second = model
        .add_project(organization, "Segundo", r"C:\segundo")
        .unwrap();
    // The strip order (project.tabs) differs from the window's tab order on purpose.
    for (project, identity) in [
        (first, "browser"),
        (second, "other"),
        (first, "terminal"),
        (first, "closed"),
    ] {
        let tab = model.ensure_tab_identity(identity).unwrap();
        model.assign_tab(project, tab).unwrap();
    }
    model.ensure_tab_identity("stand-in").unwrap();
    model.select_project(first).unwrap();

    let window_tabs = ids(&["stand-in", "terminal", "other", "browser"]);
    assert_eq!(cycle_scope(&model, &window_tabs), vec![3, 1]);

    model.select_project(second).unwrap();
    assert_eq!(cycle_scope(&model, &window_tabs), vec![2]);

    model.select_home();
    assert_eq!(cycle_scope(&model, &window_tabs), vec![0]);
}

#[test]
fn unidentified_tabs_count_as_outside_every_project() {
    let model = WorkspaceModel::new();
    assert_eq!(cycle_scope(&model, &ids(&["a", "b"])), vec![0, 1]);
}

#[test]
fn step_wraps_around_in_both_directions() {
    let scope = [4, 1, 7];
    assert_eq!(step(&scope, 4, &SessionCycleDirection::Next), Some(1));
    assert_eq!(step(&scope, 7, &SessionCycleDirection::Next), Some(4));
    assert_eq!(step(&scope, 4, &SessionCycleDirection::Previous), Some(7));
    assert_eq!(step(&scope, 1, &SessionCycleDirection::Previous), Some(4));
}

#[test]
fn step_from_outside_the_scope_lands_on_its_ends() {
    let scope = [4, 1, 7];
    assert_eq!(step(&scope, 0, &SessionCycleDirection::Next), Some(4));
    assert_eq!(step(&scope, 0, &SessionCycleDirection::Previous), Some(7));
}

#[test]
fn step_with_a_single_or_no_tab() {
    assert_eq!(step(&[2], 2, &SessionCycleDirection::Next), Some(2));
    assert_eq!(step(&[2], 2, &SessionCycleDirection::Previous), Some(2));
    assert_eq!(step(&[], 0, &SessionCycleDirection::Next), None);
}

#[test]
fn most_recent_session_falls_back_to_most_recent_tab() {
    assert_eq!(
        effective_behavior(CtrlTabBehavior::CycleMostRecentSession),
        CtrlTabBehavior::CycleMostRecentTab
    );
    assert_eq!(
        effective_behavior(CtrlTabBehavior::CycleMostRecentTab),
        CtrlTabBehavior::CycleMostRecentTab
    );
    assert_eq!(
        effective_behavior(CtrlTabBehavior::ActivatePrevNextTab),
        CtrlTabBehavior::ActivatePrevNextTab
    );
}
