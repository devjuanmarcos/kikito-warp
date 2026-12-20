use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::new_scrollable::{NewScrollable, ScrollableAppearance, SingleAxisConfig};
use warpui::elements::{
    Align, Border, ClippedScrollStateHandle, ConstrainedBox, Container, CrossAxisAlignment,
    DragBarSide, Element, Expanded, Flex, Hoverable, MainAxisSize, ParentElement, Resizable,
    ScrollbarWidth, Shrinkable,
};
use warpui::platform::Cursor;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::ui_components::text_input::TextInput;
use warpui::{AppContext, SingletonEntity, ViewHandle};

use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::widgets::{
    self, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_BACKGROUND, RED_BORDER,
    RED_TEXT, Tone,
};
use super::{ContainersAction, ContainersPanel, detail};
use crate::appearance::Appearance;
use crate::containers::docker::{ContainerAction, DockerStatus};
use crate::containers::{
    ContainerGroup, ContainerRow, ContainerState, ProjectRef, Scope, group_rows, primary_port,
    status_label, summary_line,
};
use crate::editor::EditorView;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 300.;

pub(super) fn render(
    panel: &ContainersPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let (projects, selected) = panel.projects(app);
    let rows = panel.rows(&projects, app);
    let body: Box<dyn Element> = match (&panel.detail, &panel.docker) {
        (Some(detail), DockerStatus::Running) => {
            match rows.iter().find(|row| row.container.id == detail.id) {
                Some(row) => detail::render(panel, detail, row, selected.as_ref(), appearance, app),
                None => loading(appearance, "Atualizando a lista de containers…"),
            }
        }
        (_, DockerStatus::Checking) if !panel.loaded => loading(appearance, "Procurando o Docker…"),
        (_, DockerStatus::Checking) => loading(
            appearance,
            panel
                .notice
                .as_deref()
                .unwrap_or("Esperando o Docker responder…"),
        ),
        (_, DockerStatus::NotInstalled) => not_installed(panel, appearance),
        (_, DockerStatus::Stopped) => docker_stopped(panel, selected.as_ref(), appearance, app),
        (None, DockerStatus::Running) => {
            running(panel, &rows, &projects, selected.as_ref(), appearance, app)
        }
    };
    let content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance))
        .with_child(Expanded::new(1., body).finish())
        .finish();
    Resizable::new(
        panel.width.clone(),
        Container::new(content)
            .with_background(theme.surface_1())
            .with_border(Border::left(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_dragbar_side(DragBarSide::Left)
    .on_resize(|ctx, _| ctx.notify())
    .with_bounds_callback(Box::new(|window| {
        let maximum = (window.x() - 300.).max(MINIMUM_WIDTH);
        (MINIMUM_WIDTH, maximum)
    }))
    .finish()
}

fn header(panel: &ContainersPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let status = match panel.docker {
        DockerStatus::Running => widgets::tag(appearance, "Docker rodando", Tone::Ok, true),
        DockerStatus::Stopped => widgets::tag(appearance, "Docker parado", Tone::Warn, true),
        DockerStatus::NotInstalled => {
            widgets::tag(appearance, "Indisponível", Tone::Neutral, false)
        }
        DockerStatus::Checking => widgets::tag(appearance, "Verificando…", Tone::Neutral, false),
    };
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::Docker,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Containers",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(status)
        .with_child(Expanded::new(1., Flex::row().finish()).finish())
        .with_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("header", "refresh"),
            ContainersAction::Refresh,
            Some("Atualizar lista"),
            false,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            ContainersAction::Close,
            Some("Fechar painel"),
            false,
        ))
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn centered_state(content: Box<dyn Element>) -> Box<dyn Element> {
    Align::new(
        Container::new(content)
            .with_padding_left(20.)
            .with_padding_right(20.)
            .finish(),
    )
    .finish()
}

fn loading(appearance: &Appearance, text: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    centered_state(widgets::label(
        appearance,
        text,
        12.,
        theme.sub_text_color(theme.surface_1()),
    ))
}

fn state_column(
    appearance: &Appearance,
    icon: Icon,
    title: &str,
    body: String,
    buttons: Box<dyn Element>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(sized_icon(icon, theme.hint_text_color(background), 28.))
        .with_child(widgets::strong(
            appearance,
            title,
            13.,
            theme.main_text_color(background),
        ))
        .with_child(
            ConstrainedBox::new(widgets::paragraph(
                appearance,
                body,
                12.,
                theme.sub_text_color(background),
            ))
            .with_max_width(340.)
            .finish(),
        )
        .with_child(buttons)
        .finish();
    centered_state(column)
}

fn docker_stopped(
    panel: &ContainersPanel,
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let links = &*crate::containers::ContainersSettings::as_ref(app).project_links;
    let body = match selected {
        Some(project) => {
            let linked = links
                .links
                .iter()
                .filter(|link| link.project == Some(project.id))
                .count();
            let saved = match linked {
                0 => format!("Os vínculos de {} continuam salvos.", project.name),
                1 => format!("O container vinculado a {} continua salvo.", project.name),
                count => format!(
                    "Os {count} containers vinculados a {} continuam salvos.",
                    project.name
                ),
            };
            format!("{saved} Assim que o Docker subir, o painel atualiza sozinho.")
        }
        None => "Assim que o Docker subir, o painel atualiza sozinho.".to_owned(),
    };
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.)
        .with_child(widgets::button(
            appearance,
            Some(Icon::Play),
            "Iniciar Docker Desktop",
            ButtonVariant::Primary,
            panel.mouse("state", "start-docker"),
            ContainersAction::StartDockerDesktop,
        ));
    if let Some(notice) = &panel.notice {
        let theme = appearance.theme();
        buttons.add_child(widgets::label(
            appearance,
            notice.clone(),
            11.,
            theme.hint_text_color(theme.surface_1()),
        ));
    }
    state_column(
        appearance,
        Icon::Docker,
        "O Docker Desktop não está rodando",
        body,
        buttons.finish(),
    )
}

fn not_installed(panel: &ContainersPanel, appearance: &Appearance) -> Box<dyn Element> {
    let buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.)
        .with_child(widgets::button(
            appearance,
            None,
            "Como instalar",
            ButtonVariant::Outline,
            panel.mouse("state", "install"),
            ContainersAction::OpenInstallGuide,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Tentar de novo",
            ButtonVariant::Naked,
            panel.mouse("state", "retry"),
            ContainersAction::Refresh,
        ))
        .finish();
    state_column(
        appearance,
        Icon::AlertCircle,
        "Nenhum Docker neste computador",
        "O Kikito usa o docker do computador para listar e controlar os containers. Instale o \
         Docker Desktop e o painel passa a mostrar tudo aqui."
            .to_owned(),
        buttons,
    )
}

pub(super) fn text_input(
    appearance: &Appearance,
    input: &ViewHandle<EditorView>,
    focused: bool,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.)
        .with_child(sized_icon(
            Icon::Search,
            theme.hint_text_color(theme.background()),
            12.,
        ))
        .with_child(
            Expanded::new(
                1.,
                TextInput::new(
                    input.clone(),
                    UiComponentStyles::default()
                        .set_height(14.)
                        .set_padding(Coords::uniform(0.)),
                )
                .build()
                .finish(),
            )
            .finish(),
        )
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_background(theme.background())
            .with_border(Border::all(1.).with_border_fill(if focused {
                theme.accent()
            } else {
                fg_overlay(theme, 20)
            }))
            .with_padding_left(8.)
            .with_padding_right(8.)
            .with_corner_radius(radius(4.))
            .finish(),
    )
    .with_height(24.)
    .finish()
}

fn scope_bar(
    panel: &ContainersPanel,
    rows: &[ContainerRow],
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.)
        .with_child(widgets::segment(
            appearance,
            "Este projeto",
            panel.scope == Scope::Project,
            panel.mouse("scope", "project"),
            ContainersAction::SetScope(Scope::Project),
        ))
        .with_child(widgets::segment(
            appearance,
            &format!("Todos  {}", rows.len()),
            panel.scope == Scope::All,
            panel.mouse("scope", "all"),
            ContainersAction::SetScope(Scope::All),
        ))
        .finish();
    let segments = Container::new(segments)
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(segments)
        .with_child(Expanded::new(1., Flex::row().finish()).finish())
        .with_child(
            ConstrainedBox::new(text_input(
                appearance,
                &panel.filter_input,
                panel.filter_input.is_focused(app),
            ))
            .with_width(150.)
            .finish(),
        )
        .finish();
    Container::new(row)
        .with_padding_top(10.)
        .with_padding_left(14.)
        .with_padding_right(14.)
        .finish()
}

fn summary_bar(
    panel: &ContainersPanel,
    rows: &[ContainerRow],
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(
            Expanded::new(
                1.,
                widgets::mono(
                    appearance,
                    summary_line(rows, panel.scope, selected),
                    11.,
                    theme.hint_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        )
        .with_child(widgets::button(
            appearance,
            Some(Icon::Play),
            "Subir tudo",
            ButtonVariant::Primary,
            panel.mouse("summary", "start-all"),
            ContainersAction::StartAll,
        ))
        .with_child(widgets::button(
            appearance,
            Some(Icon::Stop),
            "Parar tudo",
            ButtonVariant::Outline,
            panel.mouse("summary", "stop-all"),
            ContainersAction::StopAll,
        ))
        .finish();
    Container::new(row)
        .with_padding_top(10.)
        .with_padding_bottom(8.)
        .with_padding_left(14.)
        .with_padding_right(14.)
        .finish()
}

fn running(
    panel: &ContainersPanel,
    rows: &[ContainerRow],
    projects: &[ProjectRef],
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let groups = group_rows(rows, panel.scope, selected, projects, &panel.filter);
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(scope_bar(panel, rows, appearance, app))
        .with_child(summary_bar(panel, rows, selected, appearance));
    if let Some(notice) = &panel.notice {
        column.add_child(
            Container::new(widgets::label(
                appearance,
                notice.clone(),
                11.,
                theme.sub_text_color(theme.surface_1()),
            ))
            .with_padding_left(14.)
            .with_padding_right(14.)
            .with_padding_bottom(6.)
            .finish(),
        );
    }
    let list: Box<dyn Element> = if groups.is_empty() {
        empty_list(panel, selected, appearance)
    } else {
        scrollable(
            appearance,
            panel.list_scroll.clone(),
            container_list(panel, &groups, rows, selected, appearance),
        )
    };
    column.add_child(Expanded::new(1.3, list).finish());
    column.add_child(
        Expanded::new(1., logs_section(panel, rows, selected, appearance, app)).finish(),
    );
    column.finish()
}

pub(super) fn scrollable(
    appearance: &Appearance,
    handle: ClippedScrollStateHandle,
    child: Box<dyn Element>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    NewScrollable::vertical(
        SingleAxisConfig::Clipped { handle, child },
        theme.sub_text_color(background).into(),
        theme.font_color(background).into(),
        warpui::elements::Fill::None,
    )
    .with_vertical_scrollbar(ScrollableAppearance::new(ScrollbarWidth::Auto, true))
    .finish()
}

fn empty_list(
    panel: &ContainersPanel,
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    if !panel.filter.trim().is_empty() {
        return Container::new(widgets::label(
            appearance,
            "Nenhum container combina com o filtro.",
            12.,
            theme.sub_text_color(background),
        ))
        .with_uniform_padding(16.)
        .finish();
    }
    let (title, body) = match (panel.scope, selected) {
        (Scope::Project, Some(project)) => {
            let has_compose = panel
                .compose
                .as_ref()
                .is_some_and(|probe| probe.project == project.id && probe.file.is_some());
            (
                format!("{} ainda não tem containers", project.name),
                if has_compose {
                    "Há um compose na pasta do projeto, mas nenhum container dele existe ainda. \
                     Suba o compose ou vincule um container que já existe."
                        .to_owned()
                } else {
                    "Nenhum compose.yaml na pasta do projeto. Vincule um container que já existe, \
                     ou peça a um agente no terminal deste projeto."
                        .to_owned()
                },
            )
        }
        (Scope::Project, None) => (
            "Nenhum projeto aberto".to_owned(),
            "Abra um projeto para ver os containers dele, ou veja todos os containers do Docker."
                .to_owned(),
        ),
        (Scope::All, _) => (
            "Nenhum container neste Docker".to_owned(),
            "Quando um container for criado (docker run ou docker compose up), ele aparece aqui."
                .to_owned(),
        ),
    };
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.);
    if panel.scope == Scope::Project {
        buttons.add_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            "Vincular container",
            ButtonVariant::Primary,
            panel.mouse("empty", "link"),
            ContainersAction::SetScope(Scope::All),
        ));
        if panel
            .compose
            .as_ref()
            .is_some_and(|probe| probe.file.is_some())
        {
            buttons.add_child(widgets::button(
                appearance,
                Some(Icon::Play),
                if panel.compose_busy {
                    "Subindo…"
                } else {
                    "Subir compose do projeto"
                },
                ButtonVariant::Outline,
                panel.mouse("empty", "compose"),
                ContainersAction::ComposeUp,
            ));
        }
    }
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(10.)
        .with_child(widgets::strong(
            appearance,
            title,
            13.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::paragraph(
            appearance,
            body,
            12.,
            theme.sub_text_color(background),
        ));
    if panel.scope == Scope::Project && selected.is_some() {
        column.add_child(
            Container::new(widgets::mono(
                appearance,
                "> vincula o meu container a este projeto",
                11.,
                theme.sub_text_color(theme.background()),
            ))
            .with_uniform_padding(8.)
            .with_background(theme.background())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(4.))
            .finish(),
        );
    }
    column.add_child(buttons.finish());
    Container::new(column.finish())
        .with_padding_left(18.)
        .with_padding_right(18.)
        .with_padding_top(16.)
        .finish()
}

fn container_list(
    panel: &ContainersPanel,
    groups: &[ContainerGroup],
    rows: &[ContainerRow],
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let focused = panel.selected.as_deref().or_else(|| {
        groups
            .first()
            .and_then(|group| group.rows.first())
            .map(|row| row.container.id.as_str())
    });
    let mut list = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.);
    for group in groups {
        if group.show_header {
            list.add_child(
                Container::new(
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(8.)
                        .with_child(sized_icon(
                            Icon::Folder,
                            theme.hint_text_color(theme.surface_1()),
                            12.,
                        ))
                        .with_child(
                            Expanded::new(1., widgets::overline(appearance, &group.title)).finish(),
                        )
                        .with_child(widgets::label(
                            appearance,
                            group.rows.len().to_string(),
                            10.,
                            theme.hint_text_color(theme.surface_1()),
                        ))
                        .finish(),
                )
                .with_padding_top(6.)
                .with_padding_left(4.)
                .with_padding_right(4.)
                .finish(),
            );
        }
        for row in &group.rows {
            list.add_child(card(
                panel,
                row,
                rows,
                selected,
                focused == Some(row.container.id.as_str()),
                appearance,
            ));
        }
    }
    Container::new(list.finish())
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_padding_bottom(10.)
        .finish()
}

pub(super) fn state_colors(
    state: ContainerState,
    pending: Option<ContainerAction>,
) -> (Fill, Fill) {
    if pending.is_some() || state == ContainerState::Restarting {
        return (Fill::Solid(AMBER_DOT), Fill::Solid(AMBER_TEXT));
    }
    match state {
        ContainerState::Running => (Fill::Solid(GREEN_DOT), Fill::Solid(GREEN_TEXT)),
        ContainerState::Paused | ContainerState::Restarting | ContainerState::Removing => {
            (Fill::Solid(AMBER_DOT), Fill::Solid(AMBER_TEXT))
        }
        ContainerState::Dead => (Fill::Solid(RED_TEXT), Fill::Solid(RED_TEXT)),
        ContainerState::Created | ContainerState::Exited | ContainerState::Unknown => (
            Fill::Solid(pathfinder_color::ColorU::new(255, 255, 255, 64)),
            Fill::Solid(pathfinder_color::ColorU::new(255, 255, 255, 102)),
        ),
    }
}

/// Start/stop/restart controls of a container, or its in-flight action.
pub(super) fn action_buttons(
    panel: &ContainersPanel,
    row: &ContainerRow,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let id = row.container.id.clone();
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(4.);
    if let Some(action) = panel.pending.get(&id) {
        buttons.add_child(widgets::label(
            appearance,
            action.progress_label(),
            11.,
            Fill::Solid(AMBER_TEXT),
        ));
        return buttons.finish();
    }
    if row.container.state.is_active() {
        buttons.add_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("restart", &id),
            ContainersAction::Apply {
                action: ContainerAction::Restart,
                id: id.clone(),
            },
            Some("Reiniciar"),
            false,
        ));
        buttons.add_child(widgets::button(
            appearance,
            Some(Icon::Stop),
            "Parar",
            ButtonVariant::Outline,
            panel.mouse("stop", &id),
            ContainersAction::Apply {
                action: ContainerAction::Stop,
                id: id.clone(),
            },
        ));
    } else {
        buttons.add_child(widgets::button(
            appearance,
            Some(Icon::Play),
            "Iniciar",
            ButtonVariant::Outline,
            panel.mouse("start", &id),
            ContainersAction::Apply {
                action: ContainerAction::Start,
                id: id.clone(),
            },
        ));
    }
    buttons.add_child(widgets::icon_button(
        appearance,
        Icon::Trash,
        panel.mouse("remove", &id),
        ContainersAction::RequestRemove(id.clone()),
        Some("Remover"),
        false,
    ));
    buttons.finish()
}

fn card(
    panel: &ContainersPanel,
    row: &ContainerRow,
    rows: &[ContainerRow],
    selected: Option<&ProjectRef>,
    focused: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let container = &row.container;
    let id = container.id.clone();
    let pending = panel.pending.get(&id).copied();
    let failure = panel.failures.get(&id);
    let (dot_color, status_color) = state_colors(container.state, pending);

    let mut title = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(widgets::dot(dot_color.into(), 8.))
        .with_child(
            Shrinkable::new(
                1.,
                widgets::strong(
                    appearance,
                    container.name.clone(),
                    12.,
                    theme.main_text_color(background),
                ),
            )
            .finish(),
        )
        .with_child(widgets::tag(
            appearance,
            &row.via_label(),
            Tone::Neutral,
            false,
        ))
        .with_child(Expanded::new(1., Flex::row().finish()).finish());
    if row.project.is_none()
        && let Some(project) = selected
    {
        title.add_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            &format!("Vincular a {}", project.name),
            ButtonVariant::Naked,
            panel.mouse("link", &id),
            ContainersAction::Link(id.clone()),
        ));
    }
    title.add_child(action_buttons(panel, row, appearance));

    let status_text = match pending {
        Some(action) => action.progress_label().to_owned(),
        None if failure.is_some() => "não iniciou".to_owned(),
        None => status_label(container.state, &container.status),
    };
    let mut meta = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(
            Shrinkable::new(
                1.,
                widgets::mono(
                    appearance,
                    container.image.clone(),
                    11.,
                    theme.hint_text_color(background),
                ),
            )
            .finish(),
        );
    if let Some(port) = primary_port(container) {
        meta.add_child(widgets::pill(appearance, &port, true));
    }
    meta.add_child(Expanded::new(1., Flex::row().finish()).finish());
    meta.add_child(widgets::label(
        appearance,
        status_text,
        11.,
        if failure.is_some() {
            Fill::Solid(RED_TEXT)
        } else {
            status_color
        },
    ));

    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(5.)
        .with_child(title.finish())
        .with_child(
            Container::new(meta.finish())
                .with_padding_left(16.)
                .finish(),
        );

    if panel.confirm_remove.as_deref() == Some(id.as_str()) {
        column.add_child(remove_confirmation(panel, &container.name, appearance));
    }
    if let Some(failure) = failure {
        column.add_child(failure_details(panel, &id, failure, rows, appearance));
    }

    let (fill, border) = if failure.is_some() {
        (Some(Fill::Solid(RED_BACKGROUND)), Fill::Solid(RED_BORDER))
    } else if focused {
        (Some(fg_overlay(theme, 10)), fg_overlay(theme, 15))
    } else if row.project.is_some() {
        (Some(fg_overlay(theme, 5)), fg_overlay(theme, 10))
    } else {
        (None, fg_overlay(theme, 15))
    };
    let select_id = id.clone();
    let detail_id = id.clone();
    Hoverable::new(panel.mouse("card", &id), move |_| {
        let mut card = Container::new(column.finish())
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(8.)
            .with_padding_bottom(8.)
            .with_border(Border::all(1.).with_border_fill(border))
            .with_corner_radius(radius(6.));
        if let Some(fill) = fill {
            card = card.with_background(fill);
        }
        card.finish()
    })
    .with_defer_events_to_children()
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(ContainersAction::Select(select_id.clone()))
    })
    .on_double_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(ContainersAction::OpenDetail(detail_id.clone()))
    })
    .finish()
}

pub(super) fn remove_confirmation(
    panel: &ContainersPanel,
    name: &str,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(
            Expanded::new(
                1.,
                widgets::paragraph(
                    appearance,
                    format!("Remover {name}? Ele é parado e apagado; os volumes ficam."),
                    11.,
                    theme.sub_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        )
        .with_child(widgets::button(
            appearance,
            Some(Icon::Trash),
            "Remover",
            ButtonVariant::Danger,
            panel.mouse("confirm-remove", name),
            ContainersAction::ConfirmRemove,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("cancel-remove", name),
            ContainersAction::CancelRemove,
        ))
        .finish();
    Container::new(row).with_padding_left(16.).finish()
}

fn failure_details(
    panel: &ContainersPanel,
    id: &str,
    failure: &super::Failure,
    rows: &[ContainerRow],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.);
    if let Some((holder_id, holder_name)) = &failure.port_holder
        && rows.iter().any(|row| &row.container.id == holder_id)
    {
        buttons.add_child(widgets::button(
            appearance,
            None,
            &format!("Parar {holder_name} e iniciar"),
            ButtonVariant::Outline,
            panel.mouse("holder", id),
            ContainersAction::StopHolderAndStart {
                holder: holder_id.clone(),
                id: id.to_owned(),
            },
        ));
    }
    buttons.add_child(widgets::button(
        appearance,
        None,
        "Ver logs",
        ButtonVariant::Naked,
        panel.mouse("failure-logs", id),
        ContainersAction::Select(id.to_owned()),
    ));
    buttons.add_child(widgets::button(
        appearance,
        None,
        "Dispensar",
        ButtonVariant::Naked,
        panel.mouse("failure-dismiss", id),
        ContainersAction::DismissFailure(id.to_owned()),
    ));
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(6.)
        .with_child(widgets::paragraph(
            appearance,
            failure.message.clone(),
            12.,
            theme.sub_text_color(theme.surface_1()),
        ))
        .with_child(buttons.finish())
        .finish();
    Container::new(column).with_padding_left(16.).finish()
}

/// Log viewer body: the buffered lines of the focused container, newest at the bottom.
pub(super) fn log_box(
    panel: &ContainersPanel,
    appearance: &Appearance,
    empty: &str,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.sub_text_color(theme.background());
    let lines = panel.visible_log_lines();
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    if lines.is_empty() {
        column.add_child(widgets::mono(appearance, empty, 11., color));
    }
    for line in lines {
        let line_color = if crate::containers::is_error_line(line) {
            Fill::Solid(RED_TEXT)
        } else {
            color
        };
        column.add_child(widgets::mono(appearance, line, 11., line_color));
    }
    Container::new(scrollable(
        appearance,
        panel.log_scroll.clone(),
        Container::new(column.finish())
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(8.)
            .with_padding_bottom(8.)
            .finish(),
    ))
    .with_background(theme.background())
    .with_border(Border::all(1.).with_border_fill(theme.outline()))
    .with_corner_radius(radius(6.))
    .finish()
}

pub(super) fn empty_log_text(panel: &ContainersPanel, row: Option<&ContainerRow>) -> &'static str {
    match row {
        None => "Vincule um container ao projeto para ver os logs.",
        Some(_) if panel.logs_for.is_none() || (panel.logs.is_empty() && !panel.logs_ended) => {
            "Lendo os logs…"
        }
        Some(row) if !row.container.state.is_active() => {
            "Container parado. Clique em Iniciar para subir."
        }
        Some(_) => "Nenhuma linha de log ainda.",
    }
}

fn logs_section(
    panel: &ContainersPanel,
    rows: &[ContainerRow],
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let focused = panel
        .focused_container(app)
        .and_then(|container| rows.iter().find(|row| row.container.id == container.id));
    let mut header = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(widgets::overline(appearance, "Logs"))
        .with_child(
            Expanded::new(
                1.,
                widgets::mono(
                    appearance,
                    focused.map_or("nenhum container".to_owned(), |row| {
                        row.container.name.clone()
                    }),
                    11.,
                    theme.sub_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        );
    if let Some(row) = focused {
        let id = row.container.id.clone();
        if selected.is_some() && row.project_id() == selected.map(|project| project.id) {
            header.add_child(widgets::button(
                appearance,
                None,
                "Tirar do projeto",
                ButtonVariant::Naked,
                panel.mouse("unlink", &id),
                ContainersAction::Unlink(id.clone()),
            ));
        }
        header.add_child(widgets::icon_button(
            appearance,
            Icon::Copy,
            panel.mouse("logs-copy", &id),
            ContainersAction::CopyLogs,
            Some("Copiar logs"),
            false,
        ));
        header.add_child(widgets::icon_button(
            appearance,
            Icon::Maximize,
            panel.mouse("detail", &id),
            ContainersAction::OpenDetail(id.clone()),
            Some("Abrir detalhe"),
            false,
        ));
    }
    let header = ConstrainedBox::new(
        Container::new(header.finish())
            .with_padding_left(14.)
            .with_padding_right(8.)
            .finish(),
    )
    .with_height(32.)
    .finish();
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header)
        .with_child(
            Expanded::new(
                1.,
                Container::new(log_box(panel, appearance, empty_log_text(panel, focused)))
                    .with_padding_left(10.)
                    .with_padding_right(10.)
                    .with_padding_bottom(10.)
                    .finish(),
            )
            .finish(),
        )
        .finish()
}
