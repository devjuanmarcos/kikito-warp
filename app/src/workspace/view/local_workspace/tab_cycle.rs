use crate::local_workspace::model::WorkspaceModel;
use crate::settings::CtrlTabBehavior;

use super::super::SessionCycleDirection;

/// Indices into `workspace_tab_ids` that Ctrl+Tab cycles through, in tab strip order: the open
/// tabs of the selected project, or the tabs outside every project when none is selected, so
/// cycling never moves the local workspace selection.
pub(in crate::workspace::view) fn cycle_scope(
    model: &WorkspaceModel,
    workspace_tab_ids: &[String],
) -> Vec<usize> {
    let position = |identity: &str| workspace_tab_ids.iter().position(|id| id == identity);
    match model.selected_project() {
        Some(project_id) => model
            .project(project_id)
            .map(|project| {
                project
                    .tabs
                    .iter()
                    .filter_map(|tab_id| model.workspace_tab_id(*tab_id).and_then(position))
                    .collect()
            })
            .unwrap_or_default(),
        None => workspace_tab_ids
            .iter()
            .enumerate()
            .filter(|(_, workspace_tab_id)| {
                model
                    .tab_identity_id(workspace_tab_id)
                    .and_then(|tab_id| model.tab_owner(tab_id))
                    .is_none()
            })
            .map(|(index, _)| index)
            .collect(),
    }
}

/// Neighbor of `active` within `scope`, wrapping around. An active tab outside the scope (e.g.
/// settings) steps onto the scope's first or last tab.
pub(in crate::workspace::view) fn step(
    scope: &[usize],
    active: usize,
    direction: &SessionCycleDirection,
) -> Option<usize> {
    let len = scope.len();
    if len == 0 {
        return None;
    }
    let target = match (scope.iter().position(|index| *index == active), direction) {
        (Some(position), SessionCycleDirection::Next) => (position + 1) % len,
        (Some(position), SessionCycleDirection::Previous) => (position + len - 1) % len,
        (None, SessionCycleDirection::Next) => 0,
        (None, SessionCycleDirection::Previous) => len - 1,
    };
    Some(scope[target])
}

/// The Ctrl+Tab behavior used in the local workspace layout. Sessions span every project and
/// window, so the most-recent-session switcher falls back to the most recent tabs, which can be
/// scoped to the selected project.
pub(in crate::workspace::view) fn effective_behavior(behavior: CtrlTabBehavior) -> CtrlTabBehavior {
    match behavior {
        CtrlTabBehavior::CycleMostRecentSession | CtrlTabBehavior::CycleMostRecentTab => {
            CtrlTabBehavior::CycleMostRecentTab
        }
        CtrlTabBehavior::ActivatePrevNextTab => CtrlTabBehavior::ActivatePrevNextTab,
    }
}

#[cfg(test)]
#[path = "tab_cycle_tests.rs"]
mod tests;
