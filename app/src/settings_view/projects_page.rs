//! The "Projetos e organizações" settings page: the local organizations and the projects (folders)
//! grouped under each one, with the same edit and remove flows as the workspace context menu.

use std::path::Path;

use pathfinder_color::ColorU;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Expanded,
    Flex, MainAxisAlignment, MainAxisSize, ParentElement, Radius, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::text_layout::ClipConfig;
use warpui::{AppContext, Entity, ModelHandle, TypedActionView, View, ViewContext, ViewHandle};

use super::SettingsSection;
use super::kt_style::{
    ButtonKind, ROW_MIN_HEIGHT, TagTone, group_title, mouse_state, settings_box, settings_row,
    small_button, t_main, t_sub, tag,
};
use super::settings_page::{
    Category, MatchData, PageTitle, PageType, SettingsPageEvent, SettingsPageMeta,
    SettingsPageViewHandle, SettingsWidget,
};
use crate::appearance::Appearance;
use crate::local_workspace::model::{OrganizationId, ProjectId, ProjectPathStatus, WorkspaceModel};
use crate::ui_components::icons::Icon;
use crate::workspace::WorkspaceAction;

const PAGE_TITLE: &str = "Projetos e organizações";
const PAGE_DESCRIPTION: &str = "Organizações agrupam projetos, e cada projeto é uma pasta deste \
                                computador com as próprias abas. As mudanças valem na hora e ficam \
                                salvas localmente.";
const ORGANIZATION_TILE_SIZE: f32 = 28.;

/// Color slot an organization picked in the create/edit dialog, resolved against the theme's
/// terminal palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccentSlot {
    Blue,
    Green,
    Magenta,
    Yellow,
    Cyan,
    Red,
}

impl AccentSlot {
    /// Unknown names fall back to blue, the color new organizations start with.
    pub(super) fn from_name(name: &str) -> Self {
        match name {
            "green" => AccentSlot::Green,
            "magenta" => AccentSlot::Magenta,
            "yellow" => AccentSlot::Yellow,
            "cyan" => AccentSlot::Cyan,
            "red" => AccentSlot::Red,
            _ => AccentSlot::Blue,
        }
    }

    fn fill(self, theme: &WarpTheme, alpha: u8) -> Fill {
        let colors = &theme.terminal_colors().normal;
        let base: ColorU = match self {
            AccentSlot::Blue => colors.blue,
            AccentSlot::Green => colors.green,
            AccentSlot::Magenta => colors.magenta,
            AccentSlot::Yellow => colors.yellow,
            AccentSlot::Cyan => colors.cyan,
            AccentSlot::Red => colors.red,
        }
        .into();
        Fill::Solid(ColorU::new(base.r, base.g, base.b, alpha))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProjectEntry {
    pub(super) id: ProjectId,
    pub(super) name: String,
    pub(super) path: String,
    pub(super) status: ProjectPathStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OrganizationEntry {
    pub(super) id: OrganizationId,
    pub(super) name: String,
    pub(super) initial: String,
    pub(super) accent: AccentSlot,
    pub(super) projects: Vec<ProjectEntry>,
}

/// Snapshot of the workspace model in the order the rail and the project sidebar show it.
pub(super) fn organization_entries(model: &WorkspaceModel) -> Vec<OrganizationEntry> {
    model
        .organizations()
        .map(|organization| OrganizationEntry {
            id: organization.id,
            name: organization.name.clone(),
            initial: organization_initial(&organization.name),
            accent: AccentSlot::from_name(&organization.accent_color),
            projects: model
                .projects_for_organization(organization.id)
                .map(|project| ProjectEntry {
                    id: project.id,
                    name: project.name.clone(),
                    path: project.path.clone(),
                    status: model.project_path_status(project.id),
                })
                .collect(),
        })
        .collect()
}

pub(super) fn organization_initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_owned())
}

pub(super) fn project_count_label(count: usize) -> String {
    match count {
        0 => "Nenhum projeto".to_owned(),
        1 => "1 projeto".to_owned(),
        count => format!("{count} projetos"),
    }
}

/// Tag shown beside a project whose folder is not usable right now.
pub(super) fn path_status_tag(status: ProjectPathStatus) -> Option<(&'static str, TagTone)> {
    match status {
        ProjectPathStatus::Available => None,
        ProjectPathStatus::Checking => Some(("Verificando pasta", TagTone::Neutral)),
        ProjectPathStatus::Missing => Some(("Pasta não encontrada", TagTone::Warn)),
        ProjectPathStatus::NotDirectory => Some(("Não é uma pasta", TagTone::Warn)),
        ProjectPathStatus::Inaccessible => Some(("Sem acesso à pasta", TagTone::Warn)),
    }
}

pub(super) fn can_open_folder(status: ProjectPathStatus) -> bool {
    match status {
        ProjectPathStatus::Available => true,
        ProjectPathStatus::Checking
        | ProjectPathStatus::Missing
        | ProjectPathStatus::NotDirectory
        | ProjectPathStatus::Inaccessible => false,
    }
}

pub struct ProjectsPageView {
    page: PageType<Self>,
    local_workspace: ModelHandle<WorkspaceModel>,
}

impl ProjectsPageView {
    pub fn new(local_workspace: ModelHandle<WorkspaceModel>, ctx: &mut ViewContext<Self>) -> Self {
        ctx.observe(&local_workspace, |_, _, ctx| ctx.notify());
        Self {
            page: Self::build_page(&local_workspace),
            local_workspace,
        }
    }

    fn build_page(local_workspace: &ModelHandle<WorkspaceModel>) -> PageType<Self> {
        let organizations: Vec<Box<dyn SettingsWidget<View = Self>>> =
            vec![Box::new(OrganizationsWidget {
                local_workspace: local_workspace.clone(),
            })];
        let projects: Vec<Box<dyn SettingsWidget<View = Self>>> = vec![Box::new(ProjectsWidget {
            local_workspace: local_workspace.clone(),
        })];
        PageType::new_categorized(
            vec![
                Category::new("", organizations),
                Category::new("", projects),
            ],
            Some(PageTitle::new(PAGE_TITLE).with_description(PAGE_DESCRIPTION)),
        )
    }

    fn open_project_folder(&self, project_id: ProjectId, ctx: &mut ViewContext<Self>) {
        let Some(path) = self
            .local_workspace
            .as_ref(ctx)
            .project(project_id)
            .map(|project| project.path.clone())
        else {
            return;
        };
        ctx.open_file_path_in_explorer(Path::new(&path));
    }
}

impl Entity for ProjectsPageView {
    type Event = SettingsPageEvent;
}

impl View for ProjectsPageView {
    fn ui_name() -> &'static str {
        "ProjectsPage"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        self.page.render(self, app)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectsPageAction {
    OpenProjectFolder(ProjectId),
}

impl TypedActionView for ProjectsPageView {
    type Action = ProjectsPageAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            ProjectsPageAction::OpenProjectFolder(project_id) => {
                self.open_project_folder(*project_id, ctx)
            }
        }
    }
}

impl SettingsPageMeta for ProjectsPageView {
    fn section() -> SettingsSection {
        SettingsSection::Projects
    }

    fn should_render(&self, _ctx: &AppContext) -> bool {
        true
    }

    fn update_filter(&mut self, query: &str, ctx: &mut ViewContext<Self>) -> MatchData {
        self.page.update_filter(query, ctx)
    }

    fn scroll_to_widget(&mut self, widget_id: &'static str) {
        self.page.scroll_to_widget(widget_id)
    }

    fn clear_highlighted_widget(&mut self) {
        self.page.clear_highlighted_widget();
    }
}

impl From<ViewHandle<ProjectsPageView>> for SettingsPageViewHandle {
    fn from(view_handle: ViewHandle<ProjectsPageView>) -> Self {
        SettingsPageViewHandle::Projects(view_handle)
    }
}

/// Group title with an action aligned to its right, above a settings box.
fn group_header(
    title: &str,
    action: Box<dyn Element>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(12.)
        .with_child(Expanded::new(1., group_title(title, appearance)).finish())
        .with_child(action)
        .finish()
}

fn group(header: Box<dyn Element>, body: Box<dyn Element>) -> Box<dyn Element> {
    Flex::column()
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(header)
        .with_child(body)
        .finish()
}

/// Two-line `.srow`: a primary label above a secondary line, with actions on the right.
fn list_row(leading: Box<dyn Element>, trailing: Box<dyn Element>) -> Box<dyn Element> {
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(16.)
        .with_child(Expanded::new(1., leading).finish())
        .with_child(trailing)
        .finish();
    ConstrainedBox::new(
        Container::new(Align::new(row).finish())
            .with_vertical_padding(10.)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .finish(),
    )
    .with_min_height(ROW_MIN_HEIGHT)
    .finish()
}

fn primary_label(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    Text::new_inline(text.to_owned(), appearance.ui_font_family(), 13.)
        .with_color(t_main(appearance.theme()).into_solid())
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

fn secondary_line(text: &str, monospace: bool, appearance: &Appearance) -> Box<dyn Element> {
    let font = if monospace {
        appearance.monospace_font_family()
    } else {
        appearance.ui_font_family()
    };
    Container::new(
        Text::new_inline(text.to_owned(), font, 11.)
            .with_color(t_sub(appearance.theme()).into_solid())
            .with_clip(ClipConfig::ellipsis())
            .finish(),
    )
    .with_padding_top(2.)
    .finish()
}

fn actions_row(actions: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.)
        .with_children(actions)
        .finish()
}

fn organization_tile(entry: &OrganizationEntry, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let initial = Text::new_inline(entry.initial.clone(), appearance.ui_font_family(), 12.)
        .with_color(entry.accent.fill(theme, 255).into_solid())
        .with_style(Properties::default().weight(Weight::Bold))
        .finish();
    ConstrainedBox::new(
        Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::Center)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_child(initial)
                .finish(),
        )
        .with_background(entry.accent.fill(theme, 46))
        .with_border(Border::all(1.).with_border_fill(entry.accent.fill(theme, 76)))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
        .finish(),
    )
    .with_width(ORGANIZATION_TILE_SIZE)
    .with_height(ORGANIZATION_TILE_SIZE)
    .finish()
}

struct OrganizationsWidget {
    local_workspace: ModelHandle<WorkspaceModel>,
}

impl OrganizationsWidget {
    fn render_organization(entry: &OrganizationEntry, appearance: &Appearance) -> Box<dyn Element> {
        let id = entry.id;
        let text = Flex::column()
            .with_child(primary_label(&entry.name, appearance))
            .with_child(secondary_line(
                &project_count_label(entry.projects.len()),
                false,
                appearance,
            ))
            .finish();
        let leading = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(12.)
            .with_child(organization_tile(entry, appearance))
            .with_child(Expanded::new(1., text).finish())
            .finish();
        let edit = small_button(
            "Editar",
            Some(Icon::Pencil),
            ButtonKind::Naked,
            mouse_state("projects-page-org-edit", id as i64),
            move |ctx| {
                ctx.dispatch_typed_action(WorkspaceAction::EditLocalWorkspaceOrganization(id))
            },
            appearance,
        );
        let remove = small_button(
            "Remover",
            Some(Icon::Trash),
            ButtonKind::Naked,
            mouse_state("projects-page-org-remove", id as i64),
            move |ctx| {
                ctx.dispatch_typed_action(WorkspaceAction::RemoveLocalWorkspaceOrganization(id))
            },
            appearance,
        );
        list_row(leading, actions_row(vec![edit, remove]))
    }
}

impl SettingsWidget for OrganizationsWidget {
    type View = ProjectsPageView;

    fn search_terms(&self) -> &str {
        "organizações organização organizations organization renomear nome cor color remover \
         excluir criar nova"
    }

    fn render(
        &self,
        _view: &ProjectsPageView,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let entries = organization_entries(self.local_workspace.as_ref(app));
        let rows = if entries.is_empty() {
            vec![settings_row(
                "Nenhuma organização",
                Some("Crie uma organização para agrupar os projetos do mesmo cliente ou time."),
                None,
                appearance,
            )]
        } else {
            entries
                .iter()
                .map(|entry| Self::render_organization(entry, appearance))
                .collect()
        };
        let create = small_button(
            "Nova organização",
            Some(Icon::Plus),
            ButtonKind::Outline,
            mouse_state("projects-page-org-create", 0),
            |ctx| ctx.dispatch_typed_action(WorkspaceAction::CreateLocalWorkspaceOrganization),
            appearance,
        );
        group(
            group_header("Organizações", create, appearance),
            settings_box(rows, appearance),
        )
    }
}

struct ProjectsWidget {
    local_workspace: ModelHandle<WorkspaceModel>,
}

impl ProjectsWidget {
    fn render_project(project: &ProjectEntry, appearance: &Appearance) -> Box<dyn Element> {
        let id = project.id;
        let leading = Flex::column()
            .with_child(primary_label(&project.name, appearance))
            .with_child(secondary_line(&project.path, true, appearance))
            .finish();
        let mut actions = Vec::new();
        if let Some((label, tone)) = path_status_tag(project.status) {
            actions.push(
                Container::new(tag(label, tone, appearance))
                    .with_margin_right(4.)
                    .finish(),
            );
        }
        if can_open_folder(project.status) {
            actions.push(small_button(
                "Abrir pasta",
                Some(Icon::Folder),
                ButtonKind::Naked,
                mouse_state("projects-page-project-open", id as i64),
                move |ctx| ctx.dispatch_typed_action(ProjectsPageAction::OpenProjectFolder(id)),
                appearance,
            ));
        }
        actions.push(small_button(
            "Editar",
            Some(Icon::Pencil),
            ButtonKind::Naked,
            mouse_state("projects-page-project-edit", id as i64),
            move |ctx| ctx.dispatch_typed_action(WorkspaceAction::EditLocalWorkspaceProject(id)),
            appearance,
        ));
        actions.push(small_button(
            "Remover",
            Some(Icon::Trash),
            ButtonKind::Naked,
            mouse_state("projects-page-project-remove", id as i64),
            move |ctx| ctx.dispatch_typed_action(WorkspaceAction::RemoveLocalWorkspaceProject(id)),
            appearance,
        ));
        list_row(leading, actions_row(actions))
    }

    fn render_organization_projects(
        entry: &OrganizationEntry,
        appearance: &Appearance,
    ) -> Box<dyn Element> {
        let organization_id = entry.id;
        let rows = if entry.projects.is_empty() {
            vec![settings_row(
                "Nenhum projeto nesta organização",
                Some("Um projeto é uma pasta local; as abas abertas nele ficam juntas."),
                None,
                appearance,
            )]
        } else {
            entry
                .projects
                .iter()
                .map(|project| Self::render_project(project, appearance))
                .collect()
        };
        let create = small_button(
            "Novo projeto",
            Some(Icon::Plus),
            ButtonKind::Outline,
            mouse_state("projects-page-project-create", organization_id as i64),
            move |ctx| {
                ctx.dispatch_typed_action(WorkspaceAction::CreateLocalWorkspaceProject(
                    organization_id,
                ))
            },
            appearance,
        );
        group(
            group_header(&format!("Projetos · {}", entry.name), create, appearance),
            settings_box(rows, appearance),
        )
    }
}

impl SettingsWidget for ProjectsWidget {
    type View = ProjectsPageView;

    fn search_terms(&self) -> &str {
        "projetos projeto projects project pasta folder caminho path abrir open remover excluir \
         novo criar não encontrada"
    }

    fn should_render(&self, app: &AppContext) -> bool {
        self.local_workspace
            .as_ref(app)
            .organizations()
            .next()
            .is_some()
    }

    fn render(
        &self,
        _view: &ProjectsPageView,
        appearance: &Appearance,
        app: &AppContext,
    ) -> Box<dyn Element> {
        let entries = organization_entries(self.local_workspace.as_ref(app));
        Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(20.)
            .with_children(
                entries
                    .iter()
                    .map(|entry| Self::render_organization_projects(entry, appearance)),
            )
            .finish()
    }
}

#[cfg(test)]
#[path = "projects_page_tests.rs"]
mod tests;
