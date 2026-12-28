use kikito_environments::{Environment, Service, ServiceKind};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, Resizable, Wrap,
};
use warpui::platform::Cursor;

use super::super::context_menu::{MenuItem, menu_for};
use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::run::{Overall, Phase};
use super::{
    EnvironmentKey, EnvironmentsAction, EnvironmentsPanel, ListedEnvironment, MenuTarget,
    ProjectEnvironments, menu,
};
use crate::appearance::Appearance;
use crate::containers::Scope;
use crate::ui_components::click_menu::with_click_menu;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 360.;
const ROW_MENU_WIDTH: f32 = 200.;
pub(in crate::workspace::view::local_workspace) const RED_DOT: ColorU = ColorU {
    r: 0xD0,
    g: 0x4A,
    b: 0x3C,
    a: 0xFF,
};
pub(in crate::workspace::view::local_workspace) const GRAY_DOT: ColorU = ColorU {
    r: 0x80,
    g: 0x80,
    b: 0x80,
    a: 0xFF,
};

pub(super) fn render(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let body = if panel.loaded {
        body(panel, appearance)
    } else {
        Align::new(widgets::label(
            appearance,
            "Lendo os ambientes do projeto…",
            12.,
            theme.sub_text_color(theme.surface_1()),
        ))
        .finish()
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

pub(super) fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

pub(super) fn padded(
    content: Box<dyn Element>,
    horizontal: f32,
    top: f32,
    bottom: f32,
) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(horizontal)
        .with_padding_right(horizontal)
        .with_padding_top(top)
        .with_padding_bottom(bottom)
        .finish()
}

pub(super) fn row(spacing: f32) -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(spacing)
}

pub(super) fn column(spacing: f32) -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(spacing)
}

/// Buttons side by side, as wide as their text.
pub(super) fn button_row(buttons: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    let mut line = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.);
    for button in buttons {
        line.add_child(button);
    }
    line.finish()
}

fn header(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let running = panel
        .active
        .iter()
        .filter(|active| panel.scope == Scope::All || Some(active.place.project) == panel.project)
        .count();
    let (label, tone) = match running {
        0 => ("nenhum ativo".to_owned(), Tone::Neutral),
        1 => ("1 ativo".to_owned(), Tone::Ok),
        count => (format!("{count} ativos"), Tone::Ok),
    };
    let line = row(8.)
        .with_child(sized_icon(
            Icon::Rocket,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Ambientes",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::tag(appearance, &label, tone, false))
        .with_child(spacer())
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            EnvironmentsAction::Close,
            Some("Fechar painel"),
            false,
        ))
        .finish();
    ConstrainedBox::new(
        Container::new(line)
            .with_padding_left(14.)
            .with_padding_right(8.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn body(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let shown: Vec<&ProjectEnvironments> = panel
        .projects
        .iter()
        .filter(|project| panel.scope == Scope::All || Some(project.place.project) == panel.project)
        .collect();
    let mut page = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(scope_bar(panel, appearance));
    if let Some(notice) = &panel.notice {
        page.add_child(padded(
            widgets::paragraph(appearance, notice, 11., theme.sub_text_color(background)),
            14.,
            10.,
            0.,
        ));
    }
    if panel.workbench.is_some() {
        page.add_child(draft_bar(panel, appearance));
    }
    let empty = shown
        .iter()
        .all(|project| project.environments.is_empty() && project.error.is_none());
    if empty {
        page.add_child(Expanded::new(1., empty_state(panel, appearance)).finish());
        return page.finish();
    }
    let mut list = column(8.);
    for project in shown {
        if let Some(error) = &project.error {
            list.add_child(widgets::paragraph(
                appearance,
                format!("{}: {error}", project.name),
                11.,
                Fill::Solid(RED_TEXT),
            ));
        }
        for listed in &project.environments {
            list.add_child(card(panel, project, listed, appearance));
        }
    }
    list.add_child(widgets::paragraph(
        appearance,
        "Clique em um ambiente para ver os serviços e os terminais dele.",
        11.,
        theme.hint_text_color(background),
    ));
    page.add_child(
        Expanded::new(
            1.,
            widgets::scrollable(
                appearance,
                panel.scroll.clone(),
                padded(list.finish(), 10., 10., 12.),
            ),
        )
        .finish(),
    );
    page.finish()
}

fn scope_bar(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.)
        .with_child(widgets::segment(
            appearance,
            "Este projeto",
            panel.scope == Scope::Project,
            panel.mouse("scope", "project"),
            EnvironmentsAction::SetScope(Scope::Project),
        ))
        .with_child(widgets::segment(
            appearance,
            "Todos",
            panel.scope == Scope::All,
            panel.mouse("scope", "all"),
            EnvironmentsAction::SetScope(Scope::All),
        ))
        .finish();
    let segments = Container::new(segments)
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    let line = row(8.)
        .with_child(segments)
        .with_child(spacer())
        .with_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            "Novo ambiente",
            ButtonVariant::Outline,
            panel.mouse("scope", "new"),
            EnvironmentsAction::New,
        ))
        .finish();
    padded(line, 14., 10., 0.)
}

fn draft_bar(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let line = row(8.)
        .with_child(
            Expanded::new(
                1.,
                widgets::label(
                    appearance,
                    "Há um ambiente sendo editado.",
                    11.,
                    theme.sub_text_color(theme.surface_1()),
                ),
            )
            .finish(),
        )
        .with_child(widgets::button(
            appearance,
            None,
            "Descartar",
            ButtonVariant::Naked,
            panel.mouse("draft", "discard"),
            EnvironmentsAction::DiscardWorkbench,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Continuar",
            ButtonVariant::Outline,
            panel.mouse("draft", "resume"),
            EnvironmentsAction::ResumeWorkbench,
        ))
        .finish();
    padded(line, 14., 10., 0.)
}

fn empty_state(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let content = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(sized_icon(
            Icon::Rocket,
            theme.hint_text_color(background),
            28.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Nenhum ambiente salvo",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(
            ConstrainedBox::new(widgets::paragraph(
                appearance,
                "Um ambiente inicia banco, API e front com um clique, na ordem certa. Procuro os \
                 serviços na pasta do projeto e você escolhe.",
                12.,
                theme.sub_text_color(background),
            ))
            .with_max_width(320.)
            .finish(),
        )
        .with_child(widgets::button(
            appearance,
            None,
            "Montar ambiente",
            ButtonVariant::Primary,
            panel.mouse("empty", "new"),
            EnvironmentsAction::New,
        ))
        .finish();
    Align::new(padded(content, 20., 0., 0.)).finish()
}

pub(super) fn overall_dot(overall: Overall) -> ColorU {
    match overall {
        Overall::Stopped | Overall::Running { total: 0 } => GRAY_DOT,
        Overall::Starting { .. } => AMBER_DOT,
        Overall::Running { .. } => GREEN_DOT,
        Overall::Attention => RED_DOT,
    }
}

fn plural_services(count: usize) -> String {
    match count {
        1 => "1 serviço".to_owned(),
        count => format!("{count} serviços"),
    }
}

pub(super) fn overall_label(overall: Overall, listed: &ListedEnvironment) -> String {
    match overall {
        Overall::Stopped => match (&listed.problem, listed.environment.start_order()) {
            (Some(problem), _) => problem.clone(),
            (None, Ok(order)) => order
                .iter()
                .map(|service| service.name.as_str())
                .collect::<Vec<_>>()
                .join(" → "),
            (None, Err(error)) => format!("{error:#}"),
        },
        Overall::Starting { ready, total } => format!("iniciando · {ready} de {total} prontos"),
        Overall::Running { total: 0 } => "todos os serviços parados".to_owned(),
        Overall::Running { total } => format!("rodando · {}", plural_services(total)),
        Overall::Attention => "precisa de você".to_owned(),
    }
}

/// Starts, cancels or stops the whole environment, whichever makes sense now.
pub(super) fn toggle_button(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    overall: Overall,
    stop_label: &str,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let id = format!("{}\n{}", key.place, key.name);
    let (icon, label, action) = match overall {
        Overall::Stopped => (
            Icon::Play,
            "Iniciar",
            EnvironmentsAction::Start(key.clone()),
        ),
        Overall::Starting { .. } => (
            Icon::Stop,
            "Cancelar",
            EnvironmentsAction::Stop(key.clone()),
        ),
        Overall::Running { .. } | Overall::Attention => (
            Icon::Stop,
            stop_label,
            EnvironmentsAction::Stop(key.clone()),
        ),
    };
    widgets::button(
        appearance,
        Some(icon),
        label,
        ButtonVariant::Outline,
        panel.mouse("toggle", &id),
        action,
    )
}

fn card(
    panel: &EnvironmentsPanel,
    project: &ProjectEnvironments,
    listed: &ListedEnvironment,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let key = EnvironmentKey {
        place: project.place,
        name: listed.environment.name.clone(),
    };
    let id = format!("{}\n{}", key.place, key.name);
    let overall = panel.overall(&key);
    let environment = panel.environment(&key).unwrap_or(&listed.environment);
    let services = ordered(environment);
    let mut subtitle = match overall {
        Overall::Attention => attention_label(panel, &key, &services),
        Overall::Stopped | Overall::Starting { .. } | Overall::Running { .. } => {
            overall_label(overall, listed)
        }
    };
    if panel.scope == Scope::All || project.place.is_inner() {
        subtitle = format!("{} · {subtitle}", project.name);
    }
    let subtitle_color = match overall {
        Overall::Attention => Fill::Solid(AMBER_TEXT),
        Overall::Stopped if listed.problem.is_some() => Fill::Solid(RED_TEXT),
        Overall::Stopped | Overall::Starting { .. } | Overall::Running { .. } => {
            theme.sub_text_color(background)
        }
    };
    let mut titles = column(2.)
        .with_child(widgets::strong(
            appearance,
            listed.environment.name.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(appearance, subtitle, 11., subtitle_color));
    if overall != Overall::Stopped {
        let states = services.iter().map(|service| {
            let phase = panel.phase_of(&key, service);
            let (dot, _) = phase_colors(phase.as_ref(), None, theme);
            Flex::row()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(5.)
                .with_child(widgets::dot(dot, 6.))
                .with_child(widgets::label(
                    appearance,
                    service.name.clone(),
                    10.,
                    theme.sub_text_color(background),
                ))
                .finish()
        });
        titles.add_child(
            Wrap::row()
                .with_spacing(10.)
                .with_run_spacing(4.)
                .with_children(states)
                .finish(),
        );
    }
    let titles = titles.finish();
    let open = EnvironmentsAction::Open(key.clone());
    let state = panel.mouse("card", &id);
    let is_hovered = state.lock().unwrap().is_mouse_over_element();
    let title = Hoverable::new(state, move |_| {
        row(10.)
            .with_child(widgets::dot(overall_dot(overall), 8.))
            .with_child(Expanded::new(1., titles).finish())
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(open.clone()))
    .finish();
    let head = padded(
        row(6.)
            .with_child(Expanded::new(1., title).finish())
            .with_child(toggle_button(panel, &key, overall, "Parar", appearance))
            .with_child(widgets::icon_button(
                appearance,
                Icon::ChevronRight,
                panel.mouse("open", &id),
                EnvironmentsAction::Open(key.clone()),
                Some("Ver serviços e terminais"),
                false,
            ))
            .finish(),
        10.,
        9.,
        9.,
    );
    let mut content = column(0.).with_child(head);
    if let Some(environment) = panel.confirming(&key) {
        content.add_child(separated(
            confirmation(panel, &key, environment, appearance),
            appearance,
        ));
    }
    let mut card = Container::new(content.finish())
        .with_border(Border::all(1.).with_border_fill(if is_hovered {
            fg_overlay(theme, 20)
        } else {
            theme.outline()
        }))
        .with_corner_radius(radius(6.));
    if is_hovered || overall != Overall::Stopped {
        card = card.with_background(fg_overlay(theme, 5));
    }
    with_menu(
        panel,
        card.finish(),
        format!("environment-card:{id}"),
        MenuTarget::Environment(key.clone()),
        menu::environment_items(&key, overall, has_logs(panel, &key)),
        appearance,
    )
}

/// The services in the order they start, or as written when that order has a problem.
pub(super) fn ordered(environment: &Environment) -> Vec<&Service> {
    environment
        .start_order()
        .unwrap_or_else(|_| environment.services.iter().collect())
}

pub(super) fn attention_label(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    services: &[&Service],
) -> String {
    let names: Vec<&str> = services
        .iter()
        .filter(|service| {
            panel
                .phase_of(key, service)
                .is_some_and(|phase| phase.needs_attention())
        })
        .map(|service| service.name.as_str())
        .collect();
    format!("precisa de você · {}", names.join(", "))
}

/// Colors of the dot and of the text for a service. `already_running` is about its containers.
pub(super) fn phase_colors(
    phase: Option<&Phase>,
    already_running: Option<bool>,
    theme: &WarpTheme,
) -> (ColorU, Fill) {
    match phase {
        None if already_running == Some(true) => (GREEN_DOT, Fill::Solid(GREEN_TEXT)),
        None | Some(Phase::Waiting | Phase::Checking | Phase::Stopped) => {
            (GRAY_DOT, theme.sub_text_color(theme.surface_1()))
        }
        Some(Phase::Ready | Phase::External { .. }) => (GREEN_DOT, Fill::Solid(GREEN_TEXT)),
        Some(
            Phase::Starting
            | Phase::Restarting { .. }
            | Phase::Busy { .. }
            | Phase::DockerClosed
            | Phase::ContainerStopped { .. },
        ) => (AMBER_DOT, Fill::Solid(AMBER_TEXT)),
        Some(Phase::Failed { .. }) => (RED_DOT, Fill::Solid(RED_TEXT)),
    }
}

/// The logs stay after the environment stops, until it starts again.
pub(super) fn has_logs(panel: &EnvironmentsPanel, key: &EnvironmentKey) -> bool {
    panel.active(key).is_some() || !panel.logs_of(key).1.is_empty()
}

pub(super) fn with_menu(
    panel: &EnvironmentsPanel,
    row: Box<dyn Element>,
    position_id: String,
    target: MenuTarget,
    items: Vec<MenuItem<EnvironmentsAction>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let menu = panel
        .menu
        .as_ref()
        .filter(|(open, _)| *open == target)
        .map(|(_, offset)| {
            let menu = menu_for(
                items,
                None,
                ROW_MENU_WIDTH,
                EnvironmentsAction::CloseMenu,
                |action, _| action,
                appearance,
            );
            (*offset, menu)
        });
    with_click_menu(
        row,
        position_id,
        move |ctx, offset| {
            ctx.dispatch_typed_action(EnvironmentsAction::OpenMenu {
                target: target.clone(),
                offset,
            })
        },
        menu,
    )
}

/// Shows everything that is about to run, for environments that came from Git or an agent.
pub(super) fn confirmation(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    environment: &Environment,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let ports = panel.ports(key.place, environment);
    let id = format!("{}:{}", key.place, key.name);
    let mut commands = column(3.);
    for service in environment.start_order().unwrap_or_default() {
        let folder = match service.folder.as_str() {
            "" => ".",
            folder => folder,
        };
        commands.add_child(widgets::paragraph(
            appearance,
            format!("{folder}> {}", service.command_line(&ports)),
            11.,
            theme.main_text_color(background),
        ));
        for (name, value) in service.environment_variables(&ports) {
            commands.add_child(widgets::paragraph(
                appearance,
                format!("    {name}={value}"),
                11.,
                theme.sub_text_color(background),
            ));
        }
    }
    let content = column(8.)
        .with_child(widgets::strong(
            appearance,
            "Confira antes de iniciar",
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::paragraph(
            appearance,
            "Este ambiente veio com o projeto e ainda não rodou neste computador. \
             Ele executa:",
            11.,
            theme.sub_text_color(background),
        ))
        .with_child(boxed(commands.finish(), appearance))
        .with_child(button_row(vec![
            widgets::button(
                appearance,
                None,
                "Confiar e iniciar",
                ButtonVariant::Primary,
                panel.mouse("trust-yes", &id),
                EnvironmentsAction::TrustAndStart(key.clone()),
            ),
            widgets::button(
                appearance,
                None,
                "Editar",
                ButtonVariant::Outline,
                panel.mouse("trust-edit", &id),
                EnvironmentsAction::Edit(key.clone()),
            ),
            widgets::button(
                appearance,
                None,
                "Cancelar",
                ButtonVariant::Naked,
                panel.mouse("trust-no", &id),
                EnvironmentsAction::CancelTrust(key.clone()),
            ),
        ]))
        .finish();
    padded(content, 12., 10., 12.)
}

pub(super) fn boxed(content: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Container::new(content)
        .with_uniform_padding(10.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish()
}

fn separated(content: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(content)
        .with_border(Border::top(1.).with_border_fill(appearance.theme().outline()))
        .finish()
}

pub(super) fn phase_label(service: &Service, phase: &Phase) -> String {
    match phase {
        Phase::Waiting if service.after.is_empty() => "esperando o container parar…".to_owned(),
        Phase::Waiting => format!("espera {}", service.after.join(", ")),
        Phase::Checking => "conferindo a porta…".to_owned(),
        Phase::Starting => format!("iniciando… até: {}", service.ready.describe()),
        Phase::Ready => match service.runs_as() {
            ServiceKind::Preparation => "feito".to_owned(),
            ServiceKind::Container | ServiceKind::Command => "pronto".to_owned(),
        },
        Phase::Restarting { attempt, .. } => format!(
            "caiu; volta sozinho (tentativa {attempt} de {})",
            service.restarts
        ),
        Phase::External { .. } => "já aberto por você; continua ao parar".to_owned(),
        Phase::Busy { owner, .. } => format!("a porta está em uso por {owner}"),
        Phase::DockerClosed => "o Docker não está aberto".to_owned(),
        Phase::ContainerStopped { container } => format!("o container {container} foi parado"),
        Phase::Failed { message, .. } => message.clone(),
        Phase::Stopped => "parado por você".to_owned(),
    }
}

/// Names the containers a service starts by name, and whether they are up without it.
pub(super) fn containers_label(service: &Service, running: Option<bool>) -> Option<String> {
    let names = service.containers();
    let subject = match names.as_slice() {
        [] => return None,
        [name] => format!("container {name}"),
        names => format!("containers {}", names.join(", ")),
    };
    Some(match running {
        Some(true) => format!("{subject} · já rodando"),
        Some(false) => format!("{subject} · parado"),
        None => subject,
    })
}
