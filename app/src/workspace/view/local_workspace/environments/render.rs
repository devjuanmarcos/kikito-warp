use kikito_environments::{Environment, Ports, Ready, Service, ServiceKind};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, Resizable,
};
use warpui::platform::Cursor;

use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::run::{Overall, Phase};
use super::{
    EnvironmentKey, EnvironmentsAction, EnvironmentsPanel, ListedEnvironment, PortCheck, PortEdit,
    ProjectEnvironments,
};
use crate::appearance::Appearance;
use crate::containers::Scope;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 360.;
const RED_DOT: ColorU = ColorU {
    r: 0xD0,
    g: 0x4A,
    b: 0x3C,
    a: 0xFF,
};
const GRAY_DOT: ColorU = ColorU {
    r: 0x80,
    g: 0x80,
    b: 0x80,
    a: 0xFF,
};

pub(super) fn render(
    panel: &EnvironmentsPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let body = if panel.loaded {
        body(panel, appearance, app)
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
        .filter(|active| panel.scope == Scope::All || Some(active.project) == panel.project)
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

fn body(panel: &EnvironmentsPanel, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let shown: Vec<&ProjectEnvironments> = panel
        .projects
        .iter()
        .filter(|project| panel.scope == Scope::All || Some(project.id) == panel.project)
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
            list.add_child(card(panel, project, listed, appearance, app));
        }
    }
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

fn overall_dot(overall: Overall) -> ColorU {
    match overall {
        Overall::Stopped => GRAY_DOT,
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

fn overall_label(overall: Overall, listed: &ListedEnvironment) -> String {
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
        Overall::Running { total } => format!("rodando · {}", plural_services(total)),
        Overall::Attention => "precisa de você".to_owned(),
    }
}

fn card(
    panel: &EnvironmentsPanel,
    project: &ProjectEnvironments,
    listed: &ListedEnvironment,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let key = EnvironmentKey {
        project: project.id,
        name: listed.environment.name.clone(),
    };
    let id = format!("{}\n{}", key.project, key.name);
    let overall = panel.overall(&key);
    let expanded = panel.selected.as_ref() == Some(&key) || overall == Overall::Attention;
    let mut subtitle = overall_label(overall, listed);
    if panel.scope == Scope::All {
        subtitle = format!("{} · {subtitle}", project.name);
    }
    let subtitle_color = match overall {
        Overall::Attention => Fill::Solid(AMBER_TEXT),
        Overall::Stopped if listed.problem.is_some() => Fill::Solid(RED_TEXT),
        Overall::Stopped | Overall::Starting { .. } | Overall::Running { .. } => {
            theme.sub_text_color(background)
        }
    };
    let titles = column(2.)
        .with_child(widgets::strong(
            appearance,
            listed.environment.name.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(appearance, subtitle, 11., subtitle_color))
        .finish();
    let select = EnvironmentsAction::Select(key.clone());
    let title = Hoverable::new(panel.mouse("card", &id), move |_| {
        row(10.)
            .with_child(widgets::dot(overall_dot(overall), 8.))
            .with_child(Expanded::new(1., titles).finish())
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(select.clone()))
    .finish();
    let toggle = match overall {
        Overall::Stopped => widgets::button(
            appearance,
            Some(Icon::Play),
            "Iniciar",
            ButtonVariant::Outline,
            panel.mouse("start", &id),
            EnvironmentsAction::Start(key.clone()),
        ),
        Overall::Starting { .. } => widgets::button(
            appearance,
            Some(Icon::Stop),
            "Cancelar",
            ButtonVariant::Outline,
            panel.mouse("stop", &id),
            EnvironmentsAction::Stop(key.clone()),
        ),
        Overall::Running { .. } | Overall::Attention => widgets::button(
            appearance,
            Some(Icon::Stop),
            "Parar",
            ButtonVariant::Outline,
            panel.mouse("stop", &id),
            EnvironmentsAction::Stop(key.clone()),
        ),
    };
    let head = padded(
        row(8.)
            .with_child(Expanded::new(1., title).finish())
            .with_child(toggle)
            .finish(),
        10.,
        9.,
        9.,
    );
    let mut content = column(0.).with_child(head);
    if panel.confirming.as_ref() == Some(&key) {
        content.add_child(confirmation(panel, &key, listed, appearance));
    } else if expanded {
        content.add_child(services(panel, &key, listed, appearance, app));
    }
    let mut card = Container::new(content.finish())
        .with_border(Border::all(1.).with_border_fill(if expanded {
            fg_overlay(theme, 20)
        } else {
            theme.outline()
        }))
        .with_corner_radius(radius(6.));
    if expanded {
        card = card.with_background(fg_overlay(theme, 5));
    }
    card.finish()
}

/// Shows everything that is about to run, for environments that came from Git or an agent.
fn confirmation(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    listed: &ListedEnvironment,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let environment = &listed.environment;
    let ports = panel.ports(key.project, environment);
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
            "Este ambiente veio do projeto ou de um agente e ainda não rodou neste computador. \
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
                panel.mouse("trust", "yes"),
                EnvironmentsAction::TrustAndStart(key.clone()),
            ),
            widgets::button(
                appearance,
                None,
                "Editar",
                ButtonVariant::Outline,
                panel.mouse("trust", "edit"),
                EnvironmentsAction::Edit(key.clone()),
            ),
            widgets::button(
                appearance,
                None,
                "Cancelar",
                ButtonVariant::Naked,
                panel.mouse("trust", "no"),
                EnvironmentsAction::CancelTrust,
            ),
        ]))
        .finish();
    separated(padded(content, 12., 10., 12.), appearance)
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

fn services(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    listed: &ListedEnvironment,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let environment = panel.environment(key).unwrap_or(&listed.environment);
    let ports = panel.ports(key.project, environment);
    let order = environment
        .start_order()
        .unwrap_or_else(|_| environment.services.iter().collect());
    let mut list = column(2.);
    for (index, service) in order.into_iter().enumerate() {
        list.add_child(service_row(
            panel,
            key,
            environment,
            service,
            index,
            &ports,
            appearance,
            app,
        ));
    }
    let instructions = if environment.instructions.trim().is_empty() {
        spacer()
    } else {
        Expanded::new(
            1.,
            widgets::paragraph(
                appearance,
                environment.instructions.clone(),
                11.,
                theme.sub_text_color(background),
            ),
        )
        .finish()
    };
    list.add_child(padded(
        row(10.)
            .with_child(instructions)
            .with_child(widgets::button(
                appearance,
                None,
                "Editar",
                ButtonVariant::Naked,
                panel.mouse("edit", &format!("{}\n{}", key.project, key.name)),
                EnvironmentsAction::Edit(key.clone()),
            ))
            .finish(),
        6.,
        6.,
        2.,
    ));
    separated(padded(list.finish(), 6., 6., 6.), appearance)
}

pub(super) fn phase_label(service: &Service, phase: &Phase) -> String {
    match phase {
        Phase::Waiting => format!("espera {}", service.after.join(", ")),
        Phase::Checking => "conferindo a porta…".to_owned(),
        Phase::Starting => format!("iniciando… até: {}", service.ready.describe()),
        Phase::Ready => match service.kind {
            ServiceKind::Preparation => "feito".to_owned(),
            ServiceKind::Container | ServiceKind::Command => "pronto".to_owned(),
        },
        Phase::External => "já aberto por você; continua ao parar".to_owned(),
        Phase::Busy { owner, .. } => format!("a porta está em uso por {owner}"),
        Phase::DockerClosed => "o Docker não está aberto".to_owned(),
        Phase::Failed { message, .. } => message.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn service_row(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    environment: &Environment,
    service: &Service,
    index: usize,
    ports: &Ports,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let phase = panel.phase_of(key, service);
    let id = format!("{}\n{}\n{}", key.project, key.name, service.name);
    let (dot, color) = match &phase {
        None | Some(Phase::Waiting | Phase::Checking) => {
            (GRAY_DOT, theme.sub_text_color(background))
        }
        Some(Phase::Starting) => (AMBER_DOT, Fill::Solid(AMBER_TEXT)),
        Some(Phase::Ready | Phase::External) => (GREEN_DOT, Fill::Solid(GREEN_TEXT)),
        Some(Phase::Busy { .. } | Phase::DockerClosed) => (AMBER_DOT, Fill::Solid(AMBER_TEXT)),
        Some(Phase::Failed { .. }) => (RED_DOT, Fill::Solid(RED_TEXT)),
    };
    let detail = match &phase {
        Some(phase) => phase_label(service, phase),
        None if service.after.is_empty() => service.kind.label().to_owned(),
        None => format!("depois de {}", service.after.join(", ")),
    };
    let needs_attention = phase.as_ref().is_some_and(Phase::needs_attention);
    let detail = if needs_attention {
        widgets::paragraph(appearance, detail, 11., color)
    } else {
        widgets::label(appearance, detail, 11., color)
    };
    let titles = column(1.)
        .with_child(widgets::strong(
            appearance,
            service.name.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(detail)
        .finish();
    let number = ConstrainedBox::new(widgets::label(
        appearance,
        (index + 1).to_string(),
        11.,
        theme.sub_text_color(background),
    ))
    .with_width(12.)
    .finish();
    let show = EnvironmentsAction::ShowTerminal(key.clone(), service.name.clone());
    let title = Hoverable::new(panel.mouse("service", &id), move |_| {
        row(10.)
            .with_child(number)
            .with_child(widgets::dot(dot, 8.))
            .with_child(Expanded::new(1., titles).finish())
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(show.clone()))
    .finish();
    let mut line = row(8.).with_child(Expanded::new(1., title).finish());
    let is_ready = phase.as_ref().is_some_and(Phase::is_ready);
    if let Some(address) = web_address(service, ports).filter(|_| is_ready) {
        line.add_child(widgets::icon_button(
            appearance,
            Icon::Globe,
            panel.mouse("open", &id),
            EnvironmentsAction::OpenAddress(address),
            Some("Abrir no navegador"),
            false,
        ));
    }
    if let Some(port) = ports.get(&service.name) {
        let temporary = panel
            .overrides
            .contains_key(&(key.project, service.name.clone()));
        if temporary {
            line.add_child(widgets::tag(appearance, "só agora", Tone::Warn, false));
        }
        line.add_child(widgets::button(
            appearance,
            None,
            &format!(":{port}"),
            ButtonVariant::Outline,
            panel.mouse("port", &id),
            EnvironmentsAction::EditPort(key.clone(), service.name.clone()),
        ));
    }
    let mut content = column(6.).with_child(line.finish());
    if let Some(phase) = phase.as_ref().filter(|phase| phase.needs_attention()) {
        content.add_child(remedies(panel, key, service, phase, &id, appearance));
    }
    if let Some(edit) = panel
        .port_edit
        .as_ref()
        .filter(|edit| edit.key == *key && edit.service == service.name)
    {
        content.add_child(port_editor(
            panel,
            edit,
            environment,
            service,
            appearance,
            app,
        ));
    }
    padded(content.finish(), 6., 5., 5.)
}

/// Where the browser finds the service. Databases have a port, but not a page.
fn web_address(service: &Service, ports: &Ports) -> Option<String> {
    service.address(ports).or_else(|| {
        let port = ports.get(&service.name)?;
        (service.kind == ServiceKind::Command && service.ready == Ready::Port)
            .then(|| format!("http://localhost:{port}"))
    })
}

fn remedies(
    panel: &EnvironmentsPanel,
    key: &EnvironmentKey,
    service: &Service,
    phase: &Phase,
    id: &str,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let retry = |variant| {
        widgets::button(
            appearance,
            None,
            "Tentar de novo",
            variant,
            panel.mouse("retry", id),
            EnvironmentsAction::Retry(key.clone(), service.name.clone()),
        )
    };
    let buttons = match phase {
        Phase::Busy { suggestion, .. } => {
            let mut buttons = Vec::new();
            if let Some(port) = suggestion {
                buttons.push(widgets::button(
                    appearance,
                    None,
                    &format!("Usar {port}"),
                    ButtonVariant::Primary,
                    panel.mouse("use-port", id),
                    EnvironmentsAction::UsePortNow(key.clone(), service.name.clone(), *port),
                ));
                buttons.push(widgets::button(
                    appearance,
                    None,
                    "Escolher porta",
                    ButtonVariant::Outline,
                    panel.mouse("choose-port", id),
                    EnvironmentsAction::EditPort(key.clone(), service.name.clone()),
                ));
            }
            buttons.push(retry(ButtonVariant::Outline));
            buttons
        }
        Phase::DockerClosed => vec![
            widgets::button(
                appearance,
                None,
                "Abrir Docker e continuar",
                ButtonVariant::Primary,
                panel.mouse("docker", id),
                EnvironmentsAction::OpenDocker(key.clone()),
            ),
            retry(ButtonVariant::Outline),
        ],
        Phase::Failed { install, .. } => {
            let mut buttons = Vec::new();
            if let Some(install) = install {
                buttons.push(widgets::button(
                    appearance,
                    None,
                    &format!("Rodar {install}"),
                    ButtonVariant::Primary,
                    panel.mouse("install", id),
                    EnvironmentsAction::InstallAndRetry(key.clone(), service.name.clone()),
                ));
            }
            buttons.push(retry(if install.is_some() {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Primary
            }));
            buttons.push(widgets::button(
                appearance,
                None,
                "Ver terminal",
                ButtonVariant::Outline,
                panel.mouse("terminal", id),
                EnvironmentsAction::ShowTerminal(key.clone(), service.name.clone()),
            ));
            buttons
        }
        Phase::Waiting | Phase::Checking | Phase::Starting | Phase::Ready | Phase::External => {
            Vec::new()
        }
    };
    padded(button_row(buttons), 0., 0., 2.)
}

fn port_editor(
    panel: &EnvironmentsPanel,
    edit: &PortEdit,
    environment: &Environment,
    service: &Service,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.background();
    let muted = theme.sub_text_color(background);
    let cancel = widgets::button(
        appearance,
        None,
        "Cancelar",
        ButtonVariant::Naked,
        panel.mouse("port-edit", "cancel"),
        EnvironmentsAction::CancelPort,
    );
    if !service.uses_own_port() {
        let content = column(8.)
            .with_child(widgets::paragraph(
                appearance,
                "A porta deste serviço está fixa no comando ou no arquivo dele. Para trocar por \
                 aqui, use {porta} no comando ou em uma variável.",
                11.,
                muted,
            ))
            .with_child(button_row(vec![
                widgets::button(
                    appearance,
                    None,
                    "Editar serviço",
                    ButtonVariant::Outline,
                    panel.mouse("port-edit", "edit"),
                    EnvironmentsAction::Edit(edit.key.clone()),
                ),
                cancel,
            ]))
            .finish();
        return boxed(content, appearance);
    }
    let input = ConstrainedBox::new(widgets::field(
        appearance,
        &panel.port_input,
        panel.port_input.is_focused(app),
    ))
    .with_width(84.)
    .finish();
    let mut content = column(8.).with_child(
        row(8.)
            .with_child(widgets::label(appearance, "Nova porta", 11., muted))
            .with_child(input)
            .with_child(spacer())
            .with_child(cancel)
            .finish(),
    );
    let (message, color, suggestion) = match &edit.check {
        PortCheck::Unchanged => ("Digite outra porta.".to_owned(), muted, None),
        PortCheck::Invalid => (
            "Use um número de 1 a 65535.".to_owned(),
            Fill::Solid(RED_TEXT),
            None,
        ),
        PortCheck::Checking => ("Conferindo…".to_owned(), muted, None),
        PortCheck::Free => ("Porta livre.".to_owned(), Fill::Solid(GREEN_TEXT), None),
        PortCheck::Busy { owner, suggestion } => (
            format!("Em uso por {owner}."),
            Fill::Solid(AMBER_TEXT),
            *suggestion,
        ),
    };
    let mut status = row(8.)
        .with_child(Expanded::new(1., widgets::label(appearance, message, 11., color)).finish());
    if let Some(port) = suggestion {
        status.add_child(widgets::button(
            appearance,
            None,
            &format!("Usar {port}"),
            ButtonVariant::Outline,
            panel.mouse("port-edit", "suggestion"),
            EnvironmentsAction::SuggestPort(port),
        ));
    }
    content.add_child(status.finish());
    let dependents = environment.port_dependents(&service.name);
    if !dependents.is_empty() {
        let names: Vec<String> = dependents
            .into_iter()
            .map(|(name, variables)| {
                if variables.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name} ({})", variables.join(", "))
                }
            })
            .collect();
        content.add_child(widgets::paragraph(
            appearance,
            format!("Também muda sozinho: {}", names.join("; ")),
            11.,
            muted,
        ));
    }
    if edit.check == PortCheck::Free {
        content.add_child(button_row(vec![
            widgets::button(
                appearance,
                None,
                "Usar só agora",
                ButtonVariant::Primary,
                panel.mouse("port-edit", "now"),
                EnvironmentsAction::ApplyPort { save: false },
            ),
            widgets::button(
                appearance,
                None,
                "Salvar no ambiente",
                ButtonVariant::Outline,
                panel.mouse("port-edit", "save"),
                EnvironmentsAction::ApplyPort { save: true },
            ),
        ]));
    }
    boxed(content.finish(), appearance)
}
