mod changes;
mod commit;
#[cfg(not(windows))]
mod confirmation;
mod conflicts;
mod diff;
mod extras;
mod graph;
mod hover;
mod menus;
mod movements;
mod refs;
mod settings;

pub(crate) use commit::COMMIT_MENU_POSITION_ID;
pub(crate) use hover::positioning as commit_hover_positioning;
pub(crate) use hover::{GitCommitHover, render as commit_hover};
pub(crate) use menus::{commit_items, file_items, history_items, ref_items, repository_items};
pub(crate) use settings::{
    GRAPH_CURRENT_BRANCH_ONLY_FLAG, REMEMBER_COLLAPSED_GIT_SECTIONS_FLAG, SourceControlSettings,
    SourceControlSettingsChangedEvent, save_git_panel_preferences,
};
pub(crate) const REPOSITORY_MENU_POSITION_ID: &str = "source_control:repository_menu_button";

#[cfg(not(windows))]
pub(crate) use confirmation::discard_dialog;

use crate::appearance::Appearance;
use crate::editor::EditorView;
use crate::local_git::{
    BranchMovement, CommitFile, FileConflict, LocalBranch, LocalCommit, LocalStash,
    RepositoryStatus,
};
use warpui::ViewHandle;
use warpui::elements::{
    ClippedScrollStateHandle, Element, ResizableStateHandle, resizable_state_handle,
};

#[derive(Clone, Default)]
pub(crate) struct DiffPreview {
    pub path: Option<String>,
    pub lines: Option<Vec<crate::local_git::DiffLine>>,
    pub hunks: Vec<String>,
    pub staged: bool,
    pub untracked: bool,
    pub binary: bool,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitPanelSection {
    Repositories,
    Changes,
    Stashes,
    Movements,
    Graph,
}

/// Destructive Git actions that wait for a confirmation row in the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitConfirmation {
    DiscardAll,
    DeleteBranch(String),
    DropStash {
        commit: String,
        message: String,
    },
    ForcePush,
    DeleteRemoteBranch(String),
    RemoveRemote(String),
    GoBack {
        branch: String,
        /// Where the branch is now; it must still be there when the user confirms.
        head: String,
        before: String,
        movement: String,
        /// Newer movements that are undone together.
        later: usize,
    },
}

/// Row of the panel whose context menu is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitRefTarget {
    LocalBranch(String),
    RemoteBranch(String),
    /// A stash, by its commit.
    Stash(String),
}

/// What happens after a commit made from the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCommitFollowUp {
    None,
    Push,
    /// Pulls the tracked branch, if there is one, then pushes.
    Sync,
}

/// Remote operations of the "⋯" menu beyond fetch, pull and push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitSyncAction {
    PullRebase,
    FetchPrune,
    FetchAll,
    PushTags,
}

/// What the panel's name field is asking for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitNameForm {
    /// A tag on this commit.
    Tag(String),
    /// A remote, typed as "url" or "nome url".
    Remote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitRemoteAction {
    Fetch,
    Pull,
    Push,
}

/// Presentation state of the panel, kept apart from the repository data.
#[derive(Clone, Default)]
pub(crate) struct GitPanelState {
    pub layout: GitPanelLayout,
    pub history_menu: Option<(String, warpui::geometry::vector::Vector2F)>,
    pub commit_hover: Option<GitCommitHover>,
    pub hover_generation: u64,
    pub repositories_collapsed: bool,
    pub changes_collapsed: bool,
    pub staged_collapsed: bool,
    pub working_tree_collapsed: bool,
    pub merge_collapsed: bool,
    pub stashes_collapsed: bool,
    pub movements_open: bool,
    pub graph_collapsed: bool,
    /// "Só a atual": only commits reachable from HEAD.
    pub graph_current_only: bool,
    pub commit_menu: Option<warpui::geometry::vector::Vector2F>,
    pub branches_open: bool,
    pub expanded_commit: Option<String>,
    /// The conflicted file whose blocks are open.
    pub open_conflict: Option<String>,
    pub remote_busy: Option<GitRemoteAction>,
    /// Confirmation shown under the commit button after an operation succeeds.
    pub note: Option<String>,
    /// Unix time in milliseconds of the last successful fetch.
    pub last_fetch_ms: Option<i64>,
}

#[derive(Clone)]
pub(crate) struct GitPanelLayout {
    pub width: ResizableStateHandle,
    pub changes_height: ResizableStateHandle,
    pub graph_scroll: ClippedScrollStateHandle,
}

impl Default for GitPanelLayout {
    fn default() -> Self {
        Self {
            width: resizable_state_handle(380.),
            changes_height: resizable_state_handle(360.),
            graph_scroll: ClippedScrollStateHandle::default(),
        }
    }
}

/// One repository found in the project folder, as the "Repositórios" list shows it.
pub(crate) struct RepositoryEntry {
    /// Absolute root, used to select the repository.
    pub root: String,
    /// Root relative to the project folder ("." for the folder itself).
    pub label: String,
    pub branch: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub changes: usize,
    pub active: bool,
}

/// Everything the "Controle de versão" panel shows.
pub(crate) struct SourceControl<'a> {
    pub project_name: &'a str,
    /// Repositories in the project folder; the list shows when there is more than one.
    pub repositories: &'a [RepositoryEntry],
    pub status: Option<&'a RepositoryStatus>,
    pub history: &'a [LocalCommit],
    pub branches: &'a [LocalBranch],
    pub create_branch_from: Option<&'a str>,
    pub rename_branch: Option<&'a str>,
    pub branch_name_input: ViewHandle<EditorView>,
    pub error: Option<&'a str>,
    pub commit_input: ViewHandle<EditorView>,
    pub commit_focused: bool,
    pub diff_preview: Option<&'a DiffPreview>,
    pub amend_confirmation: bool,
    pub undo_confirmation: bool,
    pub revert_confirmation: bool,
    pub operation_pending: bool,
    pub panel: &'a GitPanelState,
    pub stashes: &'a [LocalStash],
    pub movements: &'a [BranchMovement],
    pub conflicts: &'a [FileConflict],
    /// Remote-tracking branches without a local branch of the same name.
    pub remote_branches: &'a [String],
    /// The merge, cherry-pick or revert waiting to be concluded or aborted.
    pub merging: Option<crate::local_git::PendingOperation>,
    /// Files of the expanded commit, once read.
    pub commit_files: Option<&'a [CommitFile]>,
    pub confirmation: Option<&'a GitConfirmation>,
    /// The project folder has no repository and can be initialized.
    pub can_init: bool,
    pub name_form: Option<&'a GitNameForm>,
    /// The graph shows the newest commits only; more can be loaded.
    pub history_truncated: bool,
    pub scroll_state: ClippedScrollStateHandle,
    pub maximum_width: f32,
}

pub(super) fn render(
    source_control: SourceControl<'_>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    changes::render(source_control, appearance)
}
