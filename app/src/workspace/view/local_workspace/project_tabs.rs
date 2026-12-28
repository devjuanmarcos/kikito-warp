use std::cell::RefCell;
use std::collections::HashMap;

use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warpui::elements::new_scrollable::{NewScrollable, ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Border, ClippedScrollStateHandle, ConstrainedBox, Container, CrossAxisAlignment,
    DispatchEventResult, DragAxis, Element, EventHandler, Expanded, Fill as ElementFill, Flex,
    Hoverable, MainAxisSize, ParentElement, SavePosition, ScrollTarget, ScrollToPositionMode,
    ScrollbarWidth, Shrinkable, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::geometry::vector::Vector2F;
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;

use super::super::vertical_tabs::{
    VERTICAL_TABS_ADD_TAB_POSITION_ID, VERTICAL_TABS_SETTINGS_BUTTON_POSITION_ID,
};
use super::ws_style::{
    TooltipSide, fg_overlay, mouse_state, naked_icon_button, radius, reorder_draggable, sized_icon,
    with_tooltip,
};
use crate::appearance::Appearance;
use crate::features::FeatureFlag;
use crate::local_workspace::model::{DragItem, ProjectId, WorkspaceModel};
use crate::workspace::action::{NewSessionMenuAnchor, WorkspaceAction};

const BAR_HEIGHT: f32 = 34.;
const CLOSE_SLOT: f32 = 16.;
const TAB_HEIGHT: f32 = 26.;
/// Leaves room for a few letters of the title next to the icon and the close button.
const TAB_MIN_WIDTH: f32 = 100.;
const TAB_SPACING: f32 = 4.;
const BAR_PADDING_LEFT: f32 = 8.;
const BAR_PADDING_RIGHT: f32 = 16. + WINDOW_CONTROLS_INSET + WINDOW_BUTTONS_WIDTH;
const BAR_SPACING: f32 = 8.;
const BUTTON_WIDTH: f32 = 24.;
const SCROLLBAR_WIDTH: f32 = 3.;
const TAB_MAX_WIDTH: f32 = 220.;
/// Space the native window controls occupy at the top-right of the client area. macOS has them at
/// the top-left, over the organization rail.
pub(super) const WINDOW_CONTROLS_INSET: f32 = if cfg!(target_os = "macos") { 0. } else { 138. };
/// Width of the notifications and settings buttons left of the window controls.
pub(super) const WINDOW_BUTTONS_WIDTH: f32 = 52.;

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    model: &WorkspaceModel,
    appearance: &Appearance,
    project_id: ProjectId,
    available_workspace_tabs: &[String],
    tab_titles: &HashMap<String, String>,
    browser_workspace_tabs: &[String],
    source_control_open: bool,
    containers_open: bool,
    designs_open: bool,
    environments_open: bool,
    environment_signal: Option<ColorU>,
    pull_requests_open: bool,
    archive_open: bool,
    tasks_open: bool,
    database_open: bool,
    tabs_in_sidebar: bool,
    mut rename_editor: Option<(i32, Box<dyn Element>)>,
    git_changes: usize,
    bar_width: f32,
) -> Option<Box<dyn Element>> {
    let project = model.project(project_id)?;
    let theme = appearance.theme();
    let bar_background = theme.surface_1();
    let main_text = theme.main_text_color(bar_background);
    let sub_text = theme.sub_text_color(bar_background);

    let panel_buttons = panel_buttons(
        appearance,
        source_control_open,
        containers_open,
        designs_open,
        environments_open,
        environment_signal,
        pull_requests_open,
        archive_open,
        tasks_open,
        database_open,
        git_changes,
    );

    let mut tabs = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(TAB_SPACING);
    let header_tabs: &[i32] = if tabs_in_sidebar { &[] } else { &project.tabs };
    let header_tabs: Vec<(i32, &str)> = header_tabs
        .iter()
        .filter_map(|tab_id| Some((*tab_id, model.workspace_tab_id(*tab_id)?)))
        .filter(|(_, workspace_tab_id)| {
            available_workspace_tabs
                .iter()
                .any(|id| id == workspace_tab_id)
        })
        .collect();
    let strip_width = tab_strip_width(bar_width, panel_buttons.len());
    let scrolls = tabs_overflow(header_tabs.len(), strip_width);
    let mut scrolling_tabs = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(TAB_SPACING);
    let tab_count = header_tabs.len();
    for (tab_id, workspace_tab_id) in header_tabs {
        let active = project.active_tab == Some(tab_id);
        let tab_state = mouse_state("project-tab", tab_id as i64);
        let hovered = tab_state.lock().unwrap().is_mouse_over_element();
        let title = tab_titles
            .get(workspace_tab_id)
            .filter(|title| !title.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| "Terminal".to_owned());

        let mut content = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.);
        let icon = if browser_workspace_tabs
            .iter()
            .any(|id| id == workspace_tab_id)
        {
            Icon::Globe
        } else {
            Icon::Terminal
        };
        content.add_child(sized_icon(icon, sub_text, 12.));
        let label = match rename_editor.take_if(|(renaming, _)| *renaming == tab_id) {
            Some((_, editor)) => warpui::elements::Clipped::new(editor).finish(),
            None => Text::new_inline(title, appearance.ui_font_family(), 12.)
                .with_color((if active { main_text } else { sub_text }).into())
                .soft_wrap(false)
                .with_clip(ClipConfig::ellipsis())
                .finish(),
        };
        content.add_child(Expanded::new(1., label).finish());
        // The close button sits in a fixed slot inside the row so it stays centered on the title
        // and the tab doesn't change width when it appears.
        let close: Box<dyn Element> = if hovered || active {
            let close_state = mouse_state("project-tab-close", tab_id as i64);
            Hoverable::new(close_state, move |mouse| {
                let mut button = Container::new(sized_icon(Icon::X, sub_text, 12.))
                    .with_uniform_padding(2.)
                    .with_corner_radius(radius(3.));
                if mouse.is_mouse_over_element() {
                    button = button.with_background(fg_overlay(theme, 10));
                }
                button.finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(WorkspaceAction::CloseLocalWorkspaceTab(tab_id))
            })
            .finish()
        } else {
            Flex::row().finish()
        };
        content.add_child(
            ConstrainedBox::new(close)
                .with_width(CLOSE_SLOT)
                .with_height(CLOSE_SLOT)
                .finish(),
        );

        let background = if active {
            Some(fg_overlay(theme, 10))
        } else if hovered {
            Some(fg_overlay(theme, 5))
        } else {
            None
        };
        let border_color = if active {
            Some(fg_overlay(theme, 20))
        } else if hovered {
            Some(fg_overlay(theme, 15))
        } else {
            None
        };
        let mut body = Container::new(content.finish())
            .with_padding_left(10.)
            .with_padding_right(4.)
            .with_corner_radius(radius(4.));
        if let Some(background) = background {
            body = body.with_background(background);
        }
        body = body.with_border(match border_color {
            Some(color) => Border::all(1.).with_border_fill(color),
            None => Border::all(1.),
        });
        let body = ConstrainedBox::new(body.finish())
            .with_height(TAB_HEIGHT)
            .with_min_width(TAB_MIN_WIDTH)
            .with_max_width(if scrolls {
                TAB_MIN_WIDTH
            } else {
                TAB_MAX_WIDTH
            })
            .finish();

        let tab = Hoverable::new(tab_state, |_| body)
            .with_cursor(Cursor::PointingHand)
            .with_defer_events_to_children()
            .on_click(move |ctx, _, _| {
                ctx.dispatch_typed_action(WorkspaceAction::SelectLocalWorkspaceTab(tab_id))
            })
            .finish();
        let tab = EventHandler::new(tab)
            .on_right_mouse_down(move |ctx, _, position, _| {
                ctx.dispatch_typed_action(WorkspaceAction::OpenLocalWorkspaceTabMenu {
                    tab_id,
                    position,
                });
                DispatchEventResult::StopPropagation
            })
            .finish();
        let tab = reorder_draggable(
            tab,
            DragItem::Tab(tab_id),
            DragAxis::HorizontalOnly,
            Some(4.),
            theme,
        );
        let tab = SavePosition::new(tab, &super::project_tab_position_id(tab_id)).finish();
        if scrolls {
            scrolling_tabs.add_child(tab);
        } else {
            tabs.add_child(Shrinkable::new(1., tab).finish());
        }
    }
    if scrolls {
        let scroll_state = tab_strip_scroll(
            project_id,
            project.active_tab,
            (tab_count, strip_width as i32),
        );
        let strip = NewScrollable::horizontal(
            SingleAxisConfig::Clipped {
                handle: scroll_state,
                child: scrolling_tabs.finish(),
            },
            theme.nonactive_ui_detail().into(),
            theme.active_ui_detail().into(),
            ElementFill::None,
        )
        .with_horizontal_scrollbar(ScrollableAppearance::new(
            ScrollbarWidth::Custom(SCROLLBAR_WIDTH),
            true,
        ))
        .with_remap_cross_axis_wheel_to_main_axis(true)
        .finish();
        tabs.add_child(Expanded::new(1., strip).finish());
    }
    // In sidebar mode the vertical tabs panel hosts these buttons and their position ids.
    if !tabs_in_sidebar {
        // `+` opens the session menu (shells, tab configs) the vertical tabs panel used to host; its
        // position id lets that menu anchor below this button.
        tabs.add_child(
            SavePosition::new(
                header_button(
                    appearance,
                    Icon::Plus,
                    ("tab-plus", 0),
                    "Nova aba",
                    |ctx, position| {
                        ctx.dispatch_typed_action(WorkspaceAction::ToggleNewSessionMenu {
                            anchor: NewSessionMenuAnchor::AddTabButton(position),
                        })
                    },
                ),
                VERTICAL_TABS_ADD_TAB_POSITION_ID,
            )
            .finish(),
        );
        tabs.add_child(
            SavePosition::new(
                header_button(
                    appearance,
                    Icon::Sliders,
                    ("tab-view-options", 0),
                    "Opções de visualização",
                    |ctx, _| {
                        ctx.dispatch_typed_action(WorkspaceAction::ToggleVerticalTabsSettingsPopup)
                    },
                ),
                VERTICAL_TABS_SETTINGS_BUTTON_POSITION_ID,
            )
            .finish(),
        );
    }

    let mut bar = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(BAR_SPACING);
    bar.add_child(Expanded::new(1., tabs.finish()).finish());
    bar.extend(panel_buttons);

    Some(bar_frame(appearance, bar.finish()))
}

/// Room for the tabs once the buttons around them are laid out.
fn tab_strip_width(bar_width: f32, panel_buttons: usize) -> f32 {
    bar_width
        - BAR_PADDING_LEFT
        - BAR_PADDING_RIGHT
        - panel_buttons as f32 * (BUTTON_WIDTH + BAR_SPACING)
        // The new tab and view options buttons end the strip.
        - 2. * (BUTTON_WIDTH + TAB_SPACING)
}

fn tabs_overflow(tabs: usize, strip_width: f32) -> bool {
    tabs as f32 * (TAB_MIN_WIDTH + TAB_SPACING) - TAB_SPACING > strip_width
}

type TabStripLayout = (usize, i32);

#[derive(Default)]
struct TabStripScroll {
    handle: ClippedScrollStateHandle,
    revealed: Option<(i32, TabStripLayout)>,
}

impl TabStripScroll {
    /// The active tab, when it or the strip's layout changed since the last call.
    fn tab_to_reveal(&mut self, active_tab: Option<i32>, layout: TabStripLayout) -> Option<i32> {
        let current = active_tab.map(|tab_id| (tab_id, layout));
        let changed = current != self.revealed;
        self.revealed = current;
        active_tab.filter(|_| changed)
    }
}

thread_local! {
    static TAB_STRIP_SCROLLS: RefCell<HashMap<ProjectId, TabStripScroll>> =
        RefCell::new(HashMap::new());
}

/// Scroll position of the project's tabs, which stays where the user left it until the active tab
/// needs to be revealed.
fn tab_strip_scroll(
    project_id: ProjectId,
    active_tab: Option<i32>,
    layout: TabStripLayout,
) -> ClippedScrollStateHandle {
    TAB_STRIP_SCROLLS.with_borrow_mut(|scrolls| {
        let scroll = scrolls.entry(project_id).or_default();
        if let Some(tab_id) = scroll.tab_to_reveal(active_tab, layout) {
            scroll.handle.scroll_to_position(ScrollTarget {
                position_id: super::project_tab_position_id(tab_id),
                mode: ScrollToPositionMode::FullyIntoView,
            });
        }
        scroll.handle.clone()
    })
}

#[allow(clippy::too_many_arguments)]
fn panel_buttons(
    appearance: &Appearance,
    source_control_open: bool,
    containers_open: bool,
    designs_open: bool,
    environments_open: bool,
    environment_signal: Option<ColorU>,
    pull_requests_open: bool,
    archive_open: bool,
    tasks_open: bool,
    database_open: bool,
    git_changes: usize,
) -> Vec<Box<dyn Element>> {
    let theme = appearance.theme();
    let mut buttons = Vec::new();
    #[cfg(all(
        any(windows, target_os = "macos"),
        feature = "local_fs",
        feature = "project-browser"
    ))]
    buttons.push(header_button(
        appearance,
        Icon::Globe,
        ("tab-browser", 0),
        "Navegador",
        |ctx, _| ctx.dispatch_typed_action(WorkspaceAction::OpenLocalBrowser),
    ));
    if FeatureFlag::KikitoApiClient.is_enabled() {
        buttons.push(header_button(
            appearance,
            Icon::Code2,
            ("tab-api-client", 0),
            "API",
            |ctx, _| ctx.dispatch_typed_action(WorkspaceAction::OpenLocalApiClient),
        ));
    }
    if FeatureFlag::KikitoDesigns.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::PaintBrush,
            theme.foreground(),
            designs_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceDesigns,
            ("tab-designs", 0),
            Some(("Designs", TooltipSide::BelowRight)),
        ));
    }
    if FeatureFlag::KikitoEnvironments.is_enabled() {
        let button = naked_icon_button(
            appearance,
            Icon::Rocket,
            theme.foreground(),
            environments_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceEnvironments,
            ("tab-environments", 0),
            Some(("Ambientes", TooltipSide::BelowRight)),
        );
        buttons.push(match environment_signal {
            Some(color) => {
                let mut stack = warpui::elements::Stack::new().with_child(button);
                stack.add_positioned_child(
                    super::panel_widgets::dot(color, 7.),
                    warpui::elements::OffsetPositioning::offset_from_parent(
                        pathfinder_geometry::vector::vec2f(-2., 2.),
                        warpui::elements::ParentOffsetBounds::WindowByPosition,
                        warpui::elements::ParentAnchor::TopRight,
                        warpui::elements::ChildAnchor::TopRight,
                    ),
                );
                stack.finish()
            }
            None => button,
        });
    }
    if FeatureFlag::KikitoTasks.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::TaskListBlock,
            theme.foreground(),
            tasks_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceTasks,
            ("tab-tasks", 0),
            Some(("Tarefas", TooltipSide::BelowRight)),
        ));
    }
    if FeatureFlag::KikitoArchive.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::History,
            theme.foreground(),
            archive_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceArchive,
            ("tab-archive", 0),
            Some(("Conversas do Claude", TooltipSide::BelowRight)),
        ));
    }
    if FeatureFlag::KikitoPullRequests.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::GitPullRequest,
            theme.foreground(),
            pull_requests_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspacePullRequests,
            ("tab-pull-requests", 0),
            Some(("Pull requests", TooltipSide::BelowRight)),
        ));
    }
    if FeatureFlag::KikitoDatabase.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::CoinsStacked,
            theme.foreground(),
            database_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceDatabase,
            ("tab-database", 0),
            Some(("Banco de dados", TooltipSide::BelowRight)),
        ));
    }
    if FeatureFlag::KikitoContainers.is_enabled() {
        buttons.push(naked_icon_button(
            appearance,
            Icon::Docker,
            theme.foreground(),
            containers_open.then(|| fg_overlay(theme, 10)),
            WorkspaceAction::ToggleLocalWorkspaceContainers,
            ("tab-containers", 0),
            Some(("Containers", TooltipSide::BelowRight)),
        ));
    }
    let git_button = naked_icon_button(
        appearance,
        Icon::GitBranch,
        theme.foreground(),
        source_control_open.then(|| fg_overlay(theme, 10)),
        WorkspaceAction::ToggleLocalWorkspaceSourceControl,
        ("tab-git", 0),
        Some(("Controle de versão", TooltipSide::BelowRight)),
    );
    // Like VS Code's activity bar badge: how many files have pending changes.
    if git_changes > 0 {
        let label = if git_changes > 99 {
            "99+".to_owned()
        } else {
            git_changes.to_string()
        };
        let mut stack = warpui::elements::Stack::new().with_child(git_button);
        stack.add_positioned_child(
            Container::new(
                Text::new_inline(label, appearance.ui_font_family(), 9.)
                    .with_color(theme.foreground().into())
                    .finish(),
            )
            .with_background(theme.accent())
            .with_corner_radius(radius(6.))
            .with_padding_left(3.)
            .with_padding_right(3.)
            .finish(),
            warpui::elements::OffsetPositioning::offset_from_parent(
                pathfinder_geometry::vector::vec2f(4., -3.),
                warpui::elements::ParentOffsetBounds::WindowByPosition,
                warpui::elements::ParentAnchor::TopRight,
                warpui::elements::ChildAnchor::TopRight,
            ),
        );
        buttons.push(stack.finish());
    } else {
        buttons.push(git_button);
    }

    buttons
}

/// Header shown above a view without a project (an empty organization), with its title.
pub(super) fn render_title_bar(appearance: &Appearance, title: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    let bar_background = theme.surface_1();
    let mut bar = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.);
    bar.add_child(
        Expanded::new(
            1.,
            Container::new(
                Text::new_inline(title.to_owned(), appearance.ui_font_family(), 12.)
                    .with_color(theme.main_text_color(bar_background).into())
                    .soft_wrap(false)
                    .with_clip(ClipConfig::ellipsis())
                    .finish(),
            )
            .with_padding_left(8.)
            .finish(),
        )
        .finish(),
    );
    bar_frame(appearance, bar.finish())
}

/// Header of the settings screen: a button that closes it (the settings pane shows its own title).
pub(super) fn render_settings_bar(appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut bar = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.);
    bar.add_child(
        Expanded::new(
            1.,
            Container::new(
                Text::new_inline("Configurações".to_owned(), appearance.ui_font_family(), 12.)
                    .with_style(Properties::default().weight(Weight::Semibold))
                    .with_color(theme.main_text_color(theme.surface_1()).into())
                    .soft_wrap(false)
                    .finish(),
            )
            .with_padding_left(4.)
            .finish(),
        )
        .finish(),
    );
    bar_frame(appearance, bar.finish())
}

fn bar_frame(appearance: &Appearance, bar: Box<dyn Element>) -> Box<dyn Element> {
    let theme = appearance.theme();
    ConstrainedBox::new(
        Container::new(bar)
            .with_background(theme.surface_1())
            .with_padding_top(1.)
            .with_padding_left(BAR_PADDING_LEFT)
            .with_padding_right(BAR_PADDING_RIGHT)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(BAR_HEIGHT)
    .finish()
}

/// Naked 24px header button that hands the click position to `on_click`, with a tooltip below.
pub(super) fn header_button(
    appearance: &Appearance,
    icon: Icon,
    key: (&'static str, i64),
    label: &'static str,
    on_click: impl Fn(&mut warpui::EventContext, Vector2F) + 'static,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let state = mouse_state(key.0, key.1);
    let hovered = state.lock().unwrap().is_mouse_over_element();
    let button = Hoverable::new(state, move |mouse| {
        let mut button = Container::new(sized_icon(icon, theme.foreground(), 14.))
            .with_uniform_padding(5.)
            .with_corner_radius(radius(4.));
        if mouse.is_clicked() {
            button = button.with_background(fg_overlay(theme, 15));
        } else if mouse.is_mouse_over_element() {
            button = button.with_background(fg_overlay(theme, 10));
        }
        button.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, position| on_click(ctx, position))
    .finish();
    if hovered {
        with_tooltip(
            button,
            super::ws_style::tooltip(appearance, label),
            TooltipSide::BelowRight,
        )
    } else {
        button
    }
}

#[cfg(test)]
#[path = "project_tabs_tests.rs"]
mod tests;
