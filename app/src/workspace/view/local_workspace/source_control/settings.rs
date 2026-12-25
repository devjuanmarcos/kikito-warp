use serde::{Deserialize, Serialize};
use settings::macros::define_settings_group;
use settings::{Setting as _, SupportedPlatforms, SyncToCloud};
use warp_errors::report_if_error;
use warpui::{AppContext, SingletonEntity};

use super::GitPanelState;

/// Keymap context flags that pick the enable/disable command palette entry for each toggle.
pub(crate) const GRAPH_CURRENT_BRANCH_ONLY_FLAG: &str = "SourceControlGraphCurrentBranchOnly";
pub(crate) const REMEMBER_COLLAPSED_GIT_SECTIONS_FLAG: &str =
    "SourceControlRememberCollapsedSections";

/// Sections of the "Controle de versão" panel that were left collapsed, restored on the next
/// launch when [`SourceControlSettings::remember_collapsed_sections`] is on.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Deserialize,
    Eq,
    PartialEq,
    schemars::JsonSchema,
    Serialize,
    settings_value::SettingsValue,
)]
#[schemars(description = "Seções recolhidas do painel de controle de versão.")]
pub struct CollapsedGitSections {
    #[serde(default)]
    pub repositories: bool,
    #[serde(default)]
    pub changes: bool,
    #[serde(default)]
    pub staged: bool,
    #[serde(default)]
    pub working_tree: bool,
    #[serde(default)]
    pub merge: bool,
    #[serde(default)]
    pub stashes: bool,
    /// Unlike the others, this one starts collapsed.
    #[serde(default)]
    pub movements_open: bool,
    #[serde(default)]
    pub graph: bool,
}

define_settings_group!(SourceControlSettings, settings: [
    graph_current_branch_only: GraphCurrentBranchOnly {
        type: bool,
        default: false,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "source_control.graph_current_branch_only",
        description: "Whether the source control graph shows only commits reachable from the current branch.",
    },
    remember_collapsed_sections: RememberCollapsedGitSections {
        type: bool,
        default: true,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "source_control.remember_collapsed_sections",
        description: "Whether the source control panel restores its collapsed sections on launch.",
    },
    collapsed_sections: SavedCollapsedGitSections {
        type: CollapsedGitSections,
        default: CollapsedGitSections::default(),
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: true,
    },
]);

impl GitPanelState {
    /// Initial panel state for the persisted source control preferences.
    pub(crate) fn from_preferences(
        graph_current_only: bool,
        remember_collapsed_sections: bool,
        saved_sections: CollapsedGitSections,
    ) -> Self {
        let mut state = Self {
            graph_current_only,
            ..Self::default()
        };
        if remember_collapsed_sections {
            state.apply_collapsed_sections(saved_sections);
        }
        state
    }

    pub(crate) fn from_settings(app: &AppContext) -> Self {
        let settings = SourceControlSettings::as_ref(app);
        Self::from_preferences(
            *settings.graph_current_branch_only,
            *settings.remember_collapsed_sections,
            *settings.collapsed_sections,
        )
    }

    pub(crate) fn collapsed_sections(&self) -> CollapsedGitSections {
        CollapsedGitSections {
            repositories: self.repositories_collapsed,
            changes: self.changes_collapsed,
            staged: self.staged_collapsed,
            working_tree: self.working_tree_collapsed,
            merge: self.merge_collapsed,
            stashes: self.stashes_collapsed,
            movements_open: self.movements_open,
            graph: self.graph_collapsed,
        }
    }

    fn apply_collapsed_sections(&mut self, sections: CollapsedGitSections) {
        self.repositories_collapsed = sections.repositories;
        self.changes_collapsed = sections.changes;
        self.staged_collapsed = sections.staged;
        self.working_tree_collapsed = sections.working_tree;
        self.merge_collapsed = sections.merge;
        self.stashes_collapsed = sections.stashes;
        self.movements_open = sections.movements_open;
        self.graph_collapsed = sections.graph;
    }
}

/// Saves the panel's graph filter and, when remembering is on, its collapsed sections.
pub(crate) fn save_git_panel_preferences(panel: &GitPanelState, ctx: &mut AppContext) {
    let graph_current_only = panel.graph_current_only;
    let sections = panel.collapsed_sections();
    SourceControlSettings::handle(ctx).update(ctx, |settings, ctx| {
        if *settings.graph_current_branch_only != graph_current_only {
            report_if_error!(
                settings
                    .graph_current_branch_only
                    .set_value(graph_current_only, ctx)
            );
        }
        if *settings.remember_collapsed_sections && *settings.collapsed_sections != sections {
            report_if_error!(settings.collapsed_sections.set_value(sections, ctx));
        }
    });
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
