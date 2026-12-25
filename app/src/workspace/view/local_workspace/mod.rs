mod archive;
mod containers;
mod context_menu;
mod conversation;
mod copies;
pub(super) mod create_dialog;
mod database;
mod designs;
mod dialog_ui;
mod environments;
mod home;
pub(super) mod image_cropper;
mod org_rail;
mod panel_widgets;
mod project_folders;
mod project_sidebar;
pub(super) mod project_switcher;
mod project_tabs;
mod source_control;
pub(super) mod tab_cycle;
mod tasks;
mod usage;
mod ws_style;
pub(crate) use archive::ArchivePanel;
pub(crate) use containers::ContainersPanel;
pub(crate) use conversation::{ConversationEvent, ConversationView};
pub(crate) use copies::CopiesPanel;
pub(crate) use database::DatabasePanel;
pub(crate) use designs::DesignsPanel;
pub(crate) use environments::{EnvironmentsEvent, EnvironmentsPanel, ServiceLaunch};
#[cfg(not(windows))]
pub(crate) use source_control::discard_dialog as git_discard_dialog;
pub(crate) use source_control::{
    COMMIT_MENU_POSITION_ID, DiffPreview,
    GRAPH_CURRENT_BRANCH_ONLY_FLAG as GIT_GRAPH_CURRENT_BRANCH_ONLY_FLAG, GitCommitFollowUp,
    GitCommitHover, GitConfirmation, GitNameForm, GitPanelSection, GitPanelState, GitRefTarget,
    GitRemoteAction, GitSyncAction, REMEMBER_COLLAPSED_GIT_SECTIONS_FLAG,
    REPOSITORY_MENU_POSITION_ID, RepositoryEntry, SourceControl, SourceControlSettings,
    SourceControlSettingsChangedEvent, commit_hover as git_commit_hover,
    commit_hover_positioning as git_commit_hover_positioning,
    commit_items as git_commit_menu_items, file_items as git_file_menu_items,
    history_items as git_history_menu_items, ref_items as git_ref_menu_items,
    repository_items as git_repository_menu_items, save_git_panel_preferences,
};
pub(crate) use tasks::{TaskLaunch, TasksPanel};
pub(crate) use usage::UsagePanel;

/// Window border (both sides), organization rail and project sidebar, in pixels.
const WINDOW_BORDERS_WIDTH: f32 = 2.;
const RAIL_TOTAL_WIDTH: f32 = 65.;
const SIDEBAR_TOTAL_WIDTH: f32 = 249.;

/// Room right of the organization rail and the project sidebar.
fn content_width(model: &WorkspaceModel, window_width: f32) -> f32 {
    let sidebar = if should_render_project_sidebar(model) {
        SIDEBAR_TOTAL_WIDTH
    } else {
        0.
    };
    window_width - WINDOW_BORDERS_WIDTH - RAIL_TOTAL_WIDTH - sidebar
}

pub(crate) fn maximum_source_control_width(model: &WorkspaceModel, window_width: f32) -> f32 {
    (content_width(model, window_width) - 200.).max(220.)
}

pub(crate) use home::{HomeAsk, ask_placeholder, ask_results};
use pathfinder_color::ColorU;
use pathfinder_geometry::rect::RectF;
use warpui::ViewHandle;
use warpui::elements::{
    Align, ClippedScrollStateHandle, ConstrainedBox, Container, CrossAxisAlignment, Element, Empty,
    Flex, MainAxisSize, ParentElement, SavePosition, Shrinkable, Stack, Text,
};

use super::TAB_CONTENT_POSITION_ID;
use crate::workspace::action::WorkspaceAction;

pub(super) fn preferred_open_project_tab(
    model: &WorkspaceModel,
    project_id: crate::local_workspace::model::ProjectId,
    available_workspace_tabs: &[String],
) -> Option<i32> {
    let project = model.project(project_id)?;
    let is_open = |tab_id| {
        model
            .workspace_tab_id(tab_id)
            .is_some_and(|identity| available_workspace_tabs.iter().any(|id| id == identity))
    };
    project
        .active_tab
        .filter(|tab_id| is_open(*tab_id))
        .or_else(|| project.tabs.iter().copied().find(|tab_id| is_open(*tab_id)))
}

fn project_has_open_terminal(
    model: &WorkspaceModel,
    project_id: crate::local_workspace::model::ProjectId,
    available_workspace_tabs: &[String],
) -> bool {
    preferred_open_project_tab(model, project_id, available_workspace_tabs).is_some()
}

use warp_core::ui::Icon;

use crate::appearance::Appearance;
use crate::editor::EditorView;
use crate::local_git::RepositoryStatus;
use crate::local_workspace::model::{ProjectId, WorkspaceModel};
use crate::workspace::header_toolbar_item::HeaderToolbarItemKind;

fn should_render_project_sidebar(model: &WorkspaceModel) -> bool {
    model.selected_organization().is_some()
}

/// Whether a header toolbar panel renders beside the active tab's content, whatever the tab
/// orientation: the local workspace layout never renders config panels anywhere else.
pub(super) fn renders_beside_tab_content(item: &HeaderToolbarItemKind) -> bool {
    match item {
        // The organization rail and project sidebar replace it; the sidebar tab layout renders
        // it on its own.
        HeaderToolbarItemKind::TabsPanel => false,
        HeaderToolbarItemKind::ToolsPanel
        | HeaderToolbarItemKind::AgentManagement
        | HeaderToolbarItemKind::CodeReview
        | HeaderToolbarItemKind::NotificationsMailbox => true,
    }
}

fn should_render_empty_organization_state(model: &WorkspaceModel) -> bool {
    model.selected_organization().is_some() && model.selected_project().is_none()
}

pub(super) fn can_activate_tab_in_selected_project(
    model: &WorkspaceModel,
    selected_project: Option<crate::local_workspace::model::ProjectId>,
    workspace_tab_id: &str,
) -> bool {
    let Some(project_id) = selected_project else {
        return true;
    };
    model
        .tab_identity_id(workspace_tab_id)
        .and_then(|tab_id| model.tab_owner(tab_id))
        == Some(project_id)
}

/// The project that holds `folder`, the innermost one when they are nested.
pub(super) fn project_of_folder(
    model: &WorkspaceModel,
    folder: &std::path::Path,
) -> Option<crate::local_workspace::model::ProjectId> {
    project_folders::owner(folder, &project_folders::project_folders(model))
        .map(|project| project.id)
}

/// Whether both tabs belong to the same project, or neither belongs to any.
pub(super) fn tabs_share_project(model: &WorkspaceModel, left: &str, right: &str) -> bool {
    let owner = |workspace_tab_id| {
        model
            .tab_identity_id(workspace_tab_id)
            .and_then(|tab_id| model.tab_owner(tab_id))
    };
    owner(left) == owner(right)
}

/// Position, among its project's tabs, of the nearest tab open in this window on the side `delta`
/// points to. Tabs open in other windows are not on screen, so moving past one shows nothing.
pub(super) fn open_neighbor_tab(
    model: &WorkspaceModel,
    tab_id: crate::local_workspace::model::TabId,
    delta: i32,
    available_workspace_tabs: &[String],
) -> Option<usize> {
    let project = model.project(model.tab_owner(tab_id)?)?;
    let index = project.tabs.iter().position(|id| *id == tab_id)?;
    let is_open = |position: &usize| {
        model
            .workspace_tab_id(project.tabs[*position])
            .is_some_and(|identity| available_workspace_tabs.iter().any(|id| id == identity))
    };
    if delta < 0 {
        (0..index).rev().find(is_open)
    } else {
        (index + 1..project.tabs.len()).find(is_open)
    }
}

/// Order that keeps pinned tabs first and each group's tabs together, given every tab's
/// `(pinned, group)` in the wanted order. Tabs that split a group land after it.
pub(super) fn contiguous_tab_order<G: Copy + PartialEq>(tabs: &[(bool, Option<G>)]) -> Vec<usize> {
    let mut pinned_first: Vec<usize> = (0..tabs.len()).collect();
    pinned_first.sort_by_key(|index| !tabs[*index].0);
    let mut order = Vec::with_capacity(tabs.len());
    for index in &pinned_first {
        if order.contains(index) {
            continue;
        }
        match tabs[*index].1 {
            Some(group) => order.extend(
                pinned_first
                    .iter()
                    .copied()
                    .filter(|member| tabs[*member].1 == Some(group)),
            ),
            None => order.push(*index),
        }
    }
    order
}

/// Tab to activate once the active tab at `closed_index` closes, among the `tab_count` tabs left:
/// the first listed tab from that index on, else the nearest listed one before it.
pub(super) fn tab_after_close(
    closed_index: usize,
    tab_count: usize,
    is_listed: impl Fn(usize) -> bool,
) -> Option<usize> {
    (closed_index..tab_count)
        .chain((0..closed_index.min(tab_count)).rev())
        .find(|index| is_listed(*index))
}

/// First tab outside every project, skipping those `is_excluded` rejects. Activating it never
/// moves the selection (see [`tab_activation_route`]), so it can take the main area while the
/// selection shows an empty state.
pub(super) fn first_unassigned_tab(
    model: &WorkspaceModel,
    workspace_tab_ids: &[String],
    is_excluded: impl Fn(usize) -> bool,
) -> Option<usize> {
    workspace_tab_ids
        .iter()
        .enumerate()
        .find(|(index, workspace_tab_id)| {
            !is_excluded(*index)
                && model
                    .tab_identity_id(workspace_tab_id)
                    .and_then(|tab_id| model.tab_owner(tab_id))
                    .is_none()
        })
        .map(|(index, _)| index)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TabActivationRoute {
    KeepSelection,
    Project {
        organization_id: crate::local_workspace::model::OrganizationId,
        project_id: crate::local_workspace::model::ProjectId,
    },
}

pub(super) fn tab_activation_route(
    model: &WorkspaceModel,
    workspace_tab_id: &str,
) -> TabActivationRoute {
    let target_project = model
        .tab_identity_id(workspace_tab_id)
        .and_then(|tab_id| model.tab_owner(tab_id))
        .and_then(|project_id| {
            model
                .project(project_id)
                .map(|project| (project.organization_id, project_id))
        });

    // Tabs outside every project are hidden stand-ins (e.g. the one that keeps the window open
    // after a project's last tab closes), so activating one never leaves the current view.
    match (model.selected_project(), target_project) {
        (Some(selected), Some((_, target))) if selected == target => {
            TabActivationRoute::KeepSelection
        }
        (_, Some((organization_id, project_id))) => TabActivationRoute::Project {
            organization_id,
            project_id,
        },
        (_, None) => TabActivationRoute::KeepSelection,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    model: &WorkspaceModel,
    appearance: &Appearance,
    content: Box<dyn Element>,
    search_input: ViewHandle<EditorView>,
    search_focused: bool,
    new_tab_keys: &[String],
    search_query: &str,
    project_sidebar_scroll: ClippedScrollStateHandle,
    available_workspace_tabs: &[String],
    workspace_tab_titles: &std::collections::HashMap<String, String>,
    browser_workspace_tabs: &[String],
    home_scroll: ClippedScrollStateHandle,
    home_ask: home::HomeAsk<'_>,
    git_status: Option<&RepositoryStatus>,
    source_control: Option<source_control::SourceControl<'_>>,
    containers: Option<Box<dyn Element>>,
    designs: Option<Box<dyn Element>>,
    environments: Option<Box<dyn Element>>,
    usage: Option<Box<dyn Element>>,
    archive: Option<Box<dyn Element>>,
    copies: Option<Box<dyn Element>>,
    tasks: Option<Box<dyn Element>>,
    .with_group(bindings::BindingGroup::Navigation.as_str())
    .with_context_predicate(id!("Workspace"))]);

    app.register_editable_bindings([EditableBinding::new(
    database: Option<Box<dyn Element>>,
    // Takes the place of the project's content and side panel.
    workbench: Option<Box<dyn Element>>,
    environment_signal: impl Fn(ProjectId) -> Option<ColorU>,
    tabs_in_sidebar: bool,
    rename_editor: Option<(i32, Box<dyn Element>)>,
    settings_open: bool,
    window_width: f32,
) -> Box<dyn Element> {
    let mut workspace = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    workspace.add_child(org_rail::render(model, settings_open, appearance));
    // Settings bring their own navigation column, so the project list steps aside.
    if should_render_project_sidebar(model) && !settings_open {
        workspace.add_child(project_sidebar::render(
            model,
            appearance,
            search_input,
            search_focused,
            search_query,
            project_sidebar_scroll,
            git_status,
            &environment_signal,
        ));
    }
    let tab_content_visible = settings_open
        || workbench.is_none()
            && model.selected_project().is_some_and(|project_id| {
                model.project(project_id).is_some()
                    && project_has_open_terminal(model, project_id, available_workspace_tabs)
            });
    let main_content = if settings_open {
        Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_child(project_tabs::render_settings_bar(appearance))
            .with_child(Shrinkable::new(1., content).finish())
            .finish()
    } else if let Some(project_id) = model.selected_project() {
        if model.project(project_id).is_some() {
            let theme = appearance.theme();
            let project_bar = project_tabs::render(
                model,
                appearance,
                project_id,
                available_workspace_tabs,
                workspace_tab_titles,
                browser_workspace_tabs,
                source_control.is_some(),
                containers.is_some(),
                designs.is_some(),
                environments.is_some() || workbench.is_some(),
                environment_signal(project_id),
                usage.is_some(),
                archive.is_some(),
                tasks.is_some(),
    .with_group(bindings::BindingGroup::Navigation.as_str())
    .with_context_predicate(id!("Workspace"))]);

    app.register_editable_bindings([EditableBinding::new(
                database.is_some(),
                tabs_in_sidebar,
                rename_editor,
                git_status.map_or(0, |status| status.changed_path_count()),
                content_width(model, window_width),
            )
            .unwrap_or_else(|| Flex::row().finish());
            let has_open_project_tab =
                project_has_open_terminal(model, project_id, available_workspace_tabs);
            let has_workbench = workbench.is_some();
            let project_content: Box<dyn Element> = if let Some(workbench) = workbench {
                workbench
            } else if !has_open_project_tab {
                let keys: Vec<&str> = new_tab_keys.iter().map(String::as_str).collect();
                let mut empty = Flex::column()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(12.);
                empty.add_child(
                    Text::new_inline(
                        "Projeto quietinho. Abro um terminal?",
                        appearance.ui_font_family(),
                        14.,
                    )
                    .with_color(theme.sub_text_color(theme.background()).into())
                    .finish(),
                );
                empty.add_child(dialog_ui::dialog_button(
                    appearance,
                    Some(Icon::Plus),
                    "Nova aba",
                    &keys,
                    dialog_ui::ButtonVariant::Secondary,
                    true,
                    ("empty-project-new-tab", 0),
                    move |ctx, position| {
                        ctx.dispatch_typed_action(WorkspaceAction::OpenLocalWorkspaceNewTabMenu {
                            project_id,
                            position: Some(position),
                        })
                    },
                ));
                Container::new(Align::new(empty.finish()).finish())
                    .with_background(theme.background())
                    .finish()
            } else {
                content
            };
            // The kit opens the source control panel beside the project content, under the
            // project bar.
            let side_panel = match (source_control, containers) {
                (Some(source_control), _) => {
                    Some(source_control::render(source_control, appearance))
                }
                (None, containers) => containers
                    .or(designs)
                    .or(environments)
                    .or(usage)
                    .or(archive)
                    .or(copies)
                    .or(tasks),
    .with_group(bindings::BindingGroup::Navigation.as_str())
    .with_context_predicate(id!("Workspace"))]);

    app.register_editable_bindings([EditableBinding::new(
                    .or(database),
            }
            .filter(|_| !has_workbench);
            let body = match side_panel {
                Some(side_panel) => Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .with_child(Shrinkable::new(1., project_content).finish())
                    .with_child(side_panel)
                    .finish(),
                None => project_content,
            };
            Flex::column()
                .with_main_axis_size(MainAxisSize::Max)
                .with_child(project_bar)
                .with_child(Shrinkable::new(1., body).finish())
                .finish()
        } else {
            home::render(
                model,
                appearance,
                workspace_tab_titles,
                home_scroll,
                &home_ask,
            )
        }
    } else if should_render_empty_organization_state(model) {
        empty_organization_state(model, appearance)
    } else {
        home::render(
            model,
            appearance,
            workspace_tab_titles,
            home_scroll,
            &home_ask,
        )
    };
    // Toasts are anchored to the tab content, which these screens replace.
    let main_content = if tab_content_visible {
        main_content
    } else {
        SavePosition::new(main_content, TAB_CONTENT_POSITION_ID).finish()
    };
    workspace.add_child(Shrinkable::new(1., main_content).finish());
    workspace.finish()
}

fn empty_organization_state(model: &WorkspaceModel, appearance: &Appearance) -> Box<dyn Element> {
    let Some(organization) = model
        .selected_organization()
        .and_then(|organization_id| model.organization(organization_id))
    else {
        return Empty::new().finish();
    };
    let organization_id = organization.id;
    let theme = appearance.theme();
    let mut empty = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(12.);
    empty.add_child(
        Text::new_inline(
            "Nada aqui ainda. Quer que eu crie um projeto?",
            appearance.ui_font_family(),
            14.,
        )
        .with_color(theme.sub_text_color(theme.background()).into())
        .finish(),
    );
    empty.add_child(dialog_ui::dialog_button(
        appearance,
        Some(Icon::Plus),
        "Novo projeto",
        &[],
        dialog_ui::ButtonVariant::Secondary,
        true,
        ("empty-organization-new-project", 0),
        move |ctx, _| {
            ctx.dispatch_typed_action(WorkspaceAction::CreateLocalWorkspaceProject(
                organization_id,
            ))
        },
    ));
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(project_tabs::render_title_bar(
            appearance,
            &organization.name,
        ))
        .with_child(
            Shrinkable::new(
                1.,
                Container::new(Align::new(empty.finish()).finish())
                    .with_background(theme.background())
                    .finish(),
            )
            .finish(),
        )
        .finish()
}

/// Branch checked out in the Git work tree at `path`, read from `HEAD` without spawning Git so
/// every sidebar row can show one. `None` when the folder is not a work tree.
pub(crate) async fn read_checked_out_branch(path: &str) -> Option<String> {
    let dot_git = std::path::Path::new(path).join(".git");
    let git_dir = match async_fs::read_to_string(&dot_git).await {
        Ok(pointer) => {
            let target = pointer.trim().strip_prefix("gitdir:")?.trim().to_owned();
            std::path::Path::new(path).join(target)
        }
        Err(_) => dot_git,
    };
    let head = async_fs::read_to_string(git_dir.join("HEAD")).await.ok()?;
    branch_from_head(&head)
}

fn branch_from_head(head: &str) -> Option<String> {
    let head = head.trim();
    if head.is_empty() {
        return None;
    }
    Some(match head.strip_prefix("ref: ") {
        Some(reference) => reference
            .strip_prefix("refs/heads/")
            .unwrap_or(reference)
            .to_owned(),
        None => head.chars().take(7).collect(),
    })
}

/// Splits a displayed keystroke ("⇧⌘T" on macOS, "Ctrl Shift T" elsewhere) into keycap labels.
pub(crate) fn keycaps_from_display(displayed: &str) -> Vec<String> {
    if displayed.contains(' ') {
        return displayed.split_whitespace().map(str::to_owned).collect();
    }
    let mut caps = Vec::new();
    let mut key = String::new();
    for c in displayed.chars() {
        if matches!(c, '⌃' | '⌥' | '⇧' | '⌘') && key.is_empty() {
            caps.push(c.to_string());
        } else {
            key.push(c);
        }
    }
    if !key.is_empty() {
        caps.push(key);
    }
    caps
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

/// Context menu of a project tab.
pub(crate) fn tab_menu(
    model: &WorkspaceModel,
    tab_id: i32,
    available_workspace_tabs: &[String],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let can_move =
        |delta| open_neighbor_tab(model, tab_id, delta, available_workspace_tabs).is_some();
    let mut items = vec![context_menu::MenuItem {
        label: "Renomear aba".into(),
        icon: Icon::Pencil,
        action: WorkspaceAction::RenameLocalWorkspaceTab(tab_id),
        danger: false,
        separator_before: false,
        checked: false,
    }];
    if can_move(-1) {
        items.push(context_menu::MenuItem {
            label: "Mover para a esquerda".into(),
            icon: Icon::ArrowLeft,
            action: WorkspaceAction::MoveLocalWorkspaceTab { tab_id, delta: -1 },
            danger: false,
            separator_before: false,
            checked: false,
        });
    }
    if can_move(1) {
        items.push(context_menu::MenuItem {
            label: "Mover para a direita".into(),
            icon: Icon::ArrowRight,
            action: WorkspaceAction::MoveLocalWorkspaceTab { tab_id, delta: 1 },
            danger: false,
            separator_before: false,
            checked: false,
        });
    }
    items.push(context_menu::MenuItem {
        label: "Fechar aba".into(),
        icon: Icon::X,
        action: WorkspaceAction::CloseLocalWorkspaceTab(tab_id),
        danger: true,
        separator_before: true,
        checked: false,
    });
    context_menu::menu(
        items,
        None,
        LOCAL_MENU_WIDTH,
        WorkspaceAction::DismissLocalWorkspaceMenus,
        appearance,
    )
}

const LOCAL_MENU_WIDTH: f32 = 220.;

/// Notifications and settings buttons shown left of the window controls on every screen.
pub(crate) fn window_buttons(appearance: &Appearance, has_unread: bool) -> Box<dyn Element> {
    let mut notifications = Stack::new().with_child(project_tabs::header_button(
        appearance,
        Icon::Inbox,
        ("window-notifications", 0),
        "Notificações",
        |ctx, _| {
            ctx.dispatch_typed_action(WorkspaceAction::ToggleNotificationMailbox {
                select_first: false,
            })
        },
    ));
    if has_unread {
        notifications.add_positioned_child(
            ConstrainedBox::new(
                warpui::elements::Rect::new()
                    .with_background(appearance.theme().accent())
                    .with_corner_radius(warpui::elements::CornerRadius::with_all(
                        warpui::elements::Radius::Percentage(50.),
                    ))
                    .finish(),
            )
            .with_width(6.)
            .with_height(6.)
            .finish(),
            warpui::elements::OffsetPositioning::offset_from_parent(
                pathfinder_geometry::vector::vec2f(-3., 3.),
                warpui::elements::ParentOffsetBounds::WindowByPosition,
                warpui::elements::ParentAnchor::TopRight,
                warpui::elements::ChildAnchor::TopRight,
            ),
        );
    }
    let buttons = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.)
        .with_child(notifications.finish())
        .with_child(project_tabs::header_button(
            appearance,
            Icon::Gear,
            ("window-settings", 0),
            "Configurações",
            |ctx, _| ctx.dispatch_typed_action(WorkspaceAction::ShowSettings),
        ))
        .finish();
    ConstrainedBox::new(buttons)
        .with_width(project_tabs::WINDOW_BUTTONS_WIDTH)
        .finish()
}

/// Horizontal offset of `window_buttons` from the window's right edge.
pub(crate) const WINDOW_BUTTONS_RIGHT_INSET: f32 = project_tabs::WINDOW_CONTROLS_INSET + 8.;

pub(super) fn project_row_position_id(
    project_id: crate::local_workspace::model::ProjectId,
) -> String {
    format!("local_workspace:project_row:{project_id}")
}

pub(super) fn project_tab_position_id(tab_id: crate::local_workspace::model::TabId) -> String {
    format!("local_workspace:project_tab:{tab_id}")
}

/// Index a dragged item moves to within its list, given the laid-out `rects` of the list's items
/// in order (`None` for items not on screen): past every neighbor whose midpoint the dragged
/// bounds' center has crossed along the list's axis.
pub(super) fn drag_target_index(
    current: usize,
    dragged: RectF,
    rects: &[Option<RectF>],
    vertical: bool,
) -> usize {
    let center = |rect: RectF| {
        if vertical {
            rect.center().y()
        } else {
            rect.center().x()
        }
    };
    let dragged_center = center(dragged);
    let mut target = current;
    for (index, rect) in rects.iter().enumerate().take(current).rev() {
        let Some(rect) = rect else {
            continue;
        };
        if dragged_center >= center(*rect) {
            break;
        }
        target = index;
    }
    if target != current {
        return target;
    }
    for (index, rect) in rects.iter().enumerate().skip(current + 1) {
        let Some(rect) = rect else {
            continue;
        };
        if dragged_center <= center(*rect) {
            break;
        }
        target = index;
    }
    target
}

pub(super) fn organization_tile_position_id(
    organization_id: crate::local_workspace::model::OrganizationId,
) -> String {
    format!("local_workspace:organization_tile:{organization_id}")
}

/// The open organization or project context menu and where it sits. It renders at the window's
/// root so its outside-click dismissal sees clicks anywhere in the window.
pub(crate) fn context_menu_overlay(
    model: &WorkspaceModel,
    appearance: &Appearance,
) -> Option<(Box<dyn Element>, warpui::elements::OffsetPositioning)> {
    use warpui::elements::{
        ChildAnchor, OffsetPositioning, ParentAnchor, ParentOffsetBounds, PositionedElementAnchor,
        PositionedElementOffsetBounds,
    };

    use crate::local_workspace::model::ContextMenuTarget;
    let target = model.context_menu()?;
    let menu = context_menu::render(
        target,
        model.context_menu_index(),
        model.context_menu_keyboard_active(),
        appearance,
    );
    if let Some(position) = model.context_menu_position() {
        return Some((
            menu,
            OffsetPositioning::offset_from_parent(
                position,
                ParentOffsetBounds::WindowByPosition,
                ParentAnchor::TopLeft,
                ChildAnchor::TopLeft,
            ),
        ));
    }
    let positioning = match target {
        ContextMenuTarget::Organization(id) => {
            OffsetPositioning::offset_from_save_position_element(
                organization_tile_position_id(id),
                pathfinder_geometry::vector::vec2f(
                    org_rail::RAIL_WIDTH / 2.,
                    org_rail::ORGANIZATION_TILE_SIZE / 2.,
                ),
                PositionedElementOffsetBounds::WindowByPosition,
                PositionedElementAnchor::TopLeft,
                ChildAnchor::TopLeft,
            )
        }
        ContextMenuTarget::Project(id) => OffsetPositioning::offset_from_save_position_element(
            project_row_position_id(id),
            pathfinder_geometry::vector::vec2f(-38., 3.),
            PositionedElementOffsetBounds::WindowByPosition,
            PositionedElementAnchor::TopRight,
            ChildAnchor::TopRight,
        ),
    };
    Some((menu, positioning))
}
