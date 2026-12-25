//! The panel in the place of the project's content: the services of one environment, and the
//! terminal of the chosen one.

use kikito_environments::{Environment, Ports, Ready, Service, ServiceKind};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ChildView, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, SizeConstraintCondition, SizeConstraintSwitch,
    Wrap,
};
use warpui::platform::Cursor;

use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::menu::run_again_label;
use super::render::{
    GRAY_DOT, RED_DOT, attention_label, boxed, button_row, column, confirmation, containers_label,
    ordered, overall_dot, overall_label, padded, phase_colors, phase_label, row, spacer,
    toggle_button, with_menu,
};
use super::run::{Overall, Phase};
use super::screen::{Screen, Showing};
use super::{
    EnvironmentKey, EnvironmentsAction, EnvironmentsPanel, MenuTarget, PortCheck, PortEdit, menu,
};
use crate::appearance::Appearance;

const HEADER_HEIGHT: f32 = 44.;
const BAR_HEIGHT: f32 = 40.;
const SERVICES_WIDTH: f32 = 264.;
/// Below this the services go to a line above the terminal.
const NARROW_WIDTH: f32 = 860.;
const NOTICE_MARK: f32 = 3.;

pub(super) fn render(
    panel: &EnvironmentsPanel,
    screen: &Screen,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let content = match screen {
        Screen::Workbench { .. } => match &panel.workbench {
            Some(workbench) => ChildView::new(workbench).finish(),
            None => Flex::row().finish(),
        },
        Screen::Environment { key, showing } => match panel.environment(key) {
            Some(environment) => {
                let view = EnvironmentView {
                    panel,
                    key,
                    environment,
                    services: ordered(environment),
                    ports: panel.ports(key.project, environment),
                    showing,
                    appearance,
                    app,
                };
                SizeConstraintSwitch::new(
                    view.render(false),
                    vec![(
                        SizeConstraintCondition::WidthLessThan(NARROW_WIDTH),
                        view.render(true),
                    )],
                )
                .finish()
            }
            None => missing(panel, appearance),
        },
    };
    Container::new(content)
        .with_background(appearance.theme().surface_1())
        .finish()
}

fn back_button(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    widgets::button(
        appearance,
        Some(Icon::ChevronLeft),
        "Ambientes",
        ButtonVariant::Naked,
        panel.mouse("screen", "back"),
        EnvironmentsAction::Back,
    )
}

fn missing(panel: &EnvironmentsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(bar(
            button_row(vec![back_button(panel, appearance)]),
            HEADER_HEIGHT,
            appearance,
        ))
        .with_child(
            Expanded::new(
                1.,
                Align::new(widgets::label(
                    appearance,
                    "Este ambiente não existe mais.",
                    12.,
                    theme.sub_text_color(theme.surface_1()),
                ))
                .finish(),
            )
            .finish(),
        )
        .finish()
}

fn bar(content: Box<dyn Element>, height: f32, appearance: &Appearance) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(content)
            .with_padding_left(8.)
            .with_padding_right(12.)
            .with_border(Border::bottom(1.).with_border_fill(appearance.theme().outline()))
            .finish(),
    )
    .with_height(height)
    .finish()
}

struct EnvironmentView<'a> {
    panel: &'a EnvironmentsPanel,
    key: &'a EnvironmentKey,
    environment: &'a Environment,
    services: Vec<&'a Service>,
    ports: Ports,
    showing: &'a Showing,
    appearance: &'a Appearance,
    app: &'a AppContext,
}

impl EnvironmentView<'_> {
    fn render(&self, is_narrow: bool) -> Box<dyn Element> {
        let mut page = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.header(is_narrow));
        if let Some(notice) = &self.panel.notice {
            page.add_child(self.notice(notice.clone(), GRAY_DOT, self.muted(), Vec::new()));
        }
        let content = self.content(is_narrow);
        if is_narrow {
            page.add_child(self.chips());
            page.add_child(Expanded::new(1., content).finish());
        } else {
            page.add_child(
                Expanded::new(
                    1.,
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                        .with_child(self.service_list())
                        .with_child(Expanded::new(1., content).finish())
                        .finish(),
                )
                .finish(),
            );
        }
        page.finish()
    }

    fn muted(&self) -> Fill {
        let theme = self.appearance.theme();
        theme.sub_text_color(theme.surface_1())
    }

    fn strong_color(&self) -> Fill {
        let theme = self.appearance.theme();
        theme.main_text_color(theme.surface_1())
    }

    fn id(&self, service: &Service) -> String {
        format!("{}\n{}\n{}", self.key.project, self.key.name, service.name)
    }

    fn header(&self, is_narrow: bool) -> Box<dyn Element> {
        let overall = self.panel.overall(self.key);
        let listed = self.panel.listed(self.key);
        let state = match (overall, listed) {
            (Overall::Attention, _) => attention_label(self.panel, self.key, &self.services),
            (Overall::Stopped, Some((_, listed))) if listed.problem.is_none() => {
                "parado".to_owned()
            }
            (
                Overall::Stopped | Overall::Starting { .. } | Overall::Running { .. },
                Some((_, listed)),
            ) => overall_label(overall, listed),
            (Overall::Stopped | Overall::Starting { .. } | Overall::Running { .. }, None) => {
                String::new()
            }
        };
        let color = match overall {
            Overall::Stopped => self.muted(),
            Overall::Starting { .. } | Overall::Attention => Fill::Solid(AMBER_TEXT),
            Overall::Running { total: 0 } => self.muted(),
            Overall::Running { .. } => Fill::Solid(GREEN_TEXT),
        };
        let separator = ConstrainedBox::new(
            Container::new(Flex::row().finish())
                .with_background(self.appearance.theme().outline())
                .finish(),
        )
        .with_width(1.)
        .with_height(18.)
        .finish();
        let mut line = row(10.)
            .with_child(back_button(self.panel, self.appearance))
            .with_child(separator)
            .with_child(widgets::dot(overall_dot(overall), 8.))
            .with_child(widgets::strong(
                self.appearance,
                self.key.name.clone(),
                13.,
                self.strong_color(),
            ))
            .with_child(
                Expanded::new(1., widgets::label(self.appearance, state, 11., color)).finish(),
            );
        if !is_narrow {
            if let Some((project, _)) = listed {
                line.add_child(widgets::label(
                    self.appearance,
                    project.name.clone(),
                    11.,
                    self.muted(),
                ));
            }
            line.add_child(widgets::button(
                self.appearance,
                None,
                "Editar",
                ButtonVariant::Naked,
                self.panel.mouse("screen", "edit"),
                EnvironmentsAction::Edit(self.key.clone()),
            ));
        }
        let stop_label = if is_narrow { "Parar" } else { "Parar ambiente" };
        line.add_child(toggle_button(
            self.panel,
            self.key,
            overall,
            stop_label,
            self.appearance,
        ));
        bar(line.finish(), HEADER_HEIGHT, self.appearance)
    }

    // ---- Services -----------------------------------------------------------------------------

    /// The chosen service, or the first when the chosen one left the environment.
    fn chosen(&self) -> Option<&Service> {
        match self.showing {
            Showing::Service(name) => self
                .services
                .iter()
                .find(|service| service.name == *name)
                .or(self.services.first())
                .copied(),
            Showing::Logs => None,
        }
    }

    fn detail(&self, service: &Service) -> String {
        let detail = match self.panel.phase_of(self.key, service) {
            Some(phase) => phase_label(service, &phase),
            None => containers_label(service, self.panel.is_already_running(service))
                .unwrap_or_else(|| {
                    if service.after.is_empty() {
                        service.runs_as().label().to_owned()
                    } else {
                        format!("depois de {}", service.after.join(", "))
                    }
                }),
        };
        match self.panel.falls(self.key, service) {
            0 => detail,
            1 => format!("{detail} · caiu 1 vez"),
            falls => format!("{detail} · caiu {falls} vezes"),
        }
    }

    fn service_list(&self) -> Box<dyn Element> {
        let theme = self.appearance.theme();
        let chosen = self.chosen().map(|service| service.name.as_str());
        let mut list = column(2.);
        for service in &self.services {
            list.add_child(self.service_item(service, chosen == Some(service.name.as_str())));
        }
        list.add_child(padded(
            ConstrainedBox::new(
                Container::new(Flex::row().finish())
                    .with_background(theme.outline())
                    .finish(),
            )
            .with_height(1.)
            .finish(),
            4.,
            6.,
            6.,
        ));
        let logs = row(10.)
            .with_child(sized_icon(Icon::Terminal, self.muted(), 12.))
            .with_child(widgets::label(
                self.appearance,
                "Logs juntos",
                12.,
                self.strong_color(),
            ))
            .finish();
        list.add_child(self.choice(
            logs,
            *self.showing == Showing::Logs,
            "",
            EnvironmentsAction::ShowLogs(self.key.clone()),
        ));
        if !self.environment.instructions.trim().is_empty() {
            list.add_child(padded(
                widgets::paragraph(
                    self.appearance,
                    self.environment.instructions.clone(),
                    11.,
                    self.muted(),
                ),
                10.,
                10.,
                0.,
            ));
        }
        ConstrainedBox::new(
            Container::new(widgets::scrollable(
                self.appearance,
                self.panel.services_scroll.clone(),
                padded(list.finish(), 8., 8., 8.),
            ))
            .with_border(Border::right(1.).with_border_fill(theme.outline()))
            .finish(),
        )
        .with_width(SERVICES_WIDTH)
        .finish()
    }

    fn choice(
        &self,
        content: Box<dyn Element>,
        is_chosen: bool,
        id: &str,
        action: EnvironmentsAction,
    ) -> Box<dyn Element> {
        let theme = self.appearance.theme();
        Hoverable::new(self.panel.mouse("choice", id), move |mouse| {
            let mut body =
                Container::new(padded(content, 10., 7., 7.)).with_corner_radius(radius(4.));
            if is_chosen {
                body = body.with_background(fg_overlay(theme, 10));
            } else if mouse.is_mouse_over_element() {
                body = body.with_background(fg_overlay(theme, 5));
            }
            body.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
    }

    fn service_item(&self, service: &Service, is_chosen: bool) -> Box<dyn Element> {
        let phase = self.panel.phase_of(self.key, service);
        let (dot, color) = phase_colors(
            phase.as_ref(),
            self.panel.is_already_running(service),
            self.appearance.theme(),
        );
        let titles = column(1.)
            .with_child(widgets::strong(
                self.appearance,
                service.name.clone(),
                12.,
                self.strong_color(),
            ))
            .with_child(widgets::label(
                self.appearance,
                self.detail(service),
                11.,
                color,
            ))
            .finish();
        let mut line = row(10.)
            .with_child(widgets::dot(dot, 8.))
            .with_child(Expanded::new(1., titles).finish());
        let port = self.ports.get(&service.name);
        if let Some(port) = port {
            line.add_child(widgets::mono(
                self.appearance,
                format!(":{port}"),
                11.,
                self.muted(),
            ));
        }
        let id = self.id(service);
        let item = self.choice(
            line.finish(),
            is_chosen,
            &id,
            EnvironmentsAction::ShowTerminal(self.key.clone(), service.name.clone()),
        );
        let items = menu::service_items(
            self.key,
            service,
            phase.as_ref(),
            self.open_address(service),
            port.is_some(),
        );
        if items.is_empty() {
            return item;
        }
        with_menu(
            self.panel,
            item,
            format!("environment-service:{id}"),
            MenuTarget::Service(self.key.clone(), service.name.clone()),
            items,
            self.appearance,
        )
    }

    /// The services and the joined logs in one line, for a small window.
    fn chips(&self) -> Box<dyn Element> {
        let theme = self.appearance.theme();
        let chosen = self.chosen().map(|service| service.name.as_str());
        let mut chips: Vec<Box<dyn Element>> = self
            .services
            .iter()
            .map(|service| {
                let phase = self.panel.phase_of(self.key, service);
                let already_running = self.panel.is_already_running(service);
                let (dot, _) = phase_colors(phase.as_ref(), already_running, theme);
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(4.)
                    .with_child(widgets::dot(dot, 8.))
                    .with_child(widgets::segment(
                        self.appearance,
                        &service.name,
                        chosen == Some(service.name.as_str()),
                        self.panel.mouse("chip", &self.id(service)),
                        EnvironmentsAction::ShowTerminal(self.key.clone(), service.name.clone()),
                    ))
                    .finish()
            })
            .collect();
        chips.push(widgets::segment(
            self.appearance,
            "Logs juntos",
            *self.showing == Showing::Logs,
            self.panel.mouse("chip", ""),
            EnvironmentsAction::ShowLogs(self.key.clone()),
        ));
        Container::new(padded(
            Wrap::row()
                .with_spacing(12.)
                .with_run_spacing(6.)
                .with_children(chips)
                .finish(),
            12.,
            8.,
            8.,
        ))
        .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
        .finish()
    }

    // ---- The chosen service -------------------------------------------------------------------

    fn content(&self, is_narrow: bool) -> Box<dyn Element> {
        if let Some(environment) = self.panel.confirming(self.key) {
            return widgets::scrollable(
                self.appearance,
                self.panel.scroll.clone(),
                padded(
                    confirmation(self.panel, self.key, environment, self.appearance),
                    8.,
                    8.,
                    8.,
                ),
            );
        }
        let Some(service) = self.chosen() else {
            return match &self.panel.logs_view {
                Some(logs) => ChildView::new(logs).finish(),
                None => Flex::row().finish(),
            };
        };
        let phase = self.panel.phase_of(self.key, service);
        let mut page = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(self.service_bar(service, phase.as_ref(), is_narrow));
        if let Some(phase) = &phase
            && let Some(notice) = self.service_notice(service, phase)
        {
            page.add_child(notice);
        }
        if let Some(edit) = self
            .panel
            .port_edit
            .as_ref()
            .filter(|edit| edit.key == *self.key && edit.service == service.name)
        {
            page.add_child(padded(
                port_editor(
                    self.panel,
                    edit,
                    self.environment,
                    service,
                    self.appearance,
                    self.app,
                ),
                12.,
                10.,
                10.,
            ));
        }
        let terminal = phase
            .as_ref()
            .and_then(|_| self.panel.run_of(self.key.project, service))
            .and_then(|run| run.terminal.as_ref());
        let body = match terminal {
            Some(terminal) => ChildView::new(&terminal.pane_group).finish(),
            None => self.without_terminal(service, phase.as_ref()),
        };
        page.add_child(
            Expanded::new(
                1.,
                Container::new(body)
                    .with_background(self.appearance.theme().background())
                    .finish(),
            )
            .finish(),
        );
        page.finish()
    }

    /// Address to open now, for a service that answers.
    fn open_address(&self, service: &Service) -> Option<String> {
        let phase = self.panel.phase_of(self.key, service)?;
        web_address(service, &self.ports).filter(|_| phase.is_ready())
    }

    fn service_bar(
        &self,
        service: &Service,
        phase: Option<&Phase>,
        is_narrow: bool,
    ) -> Box<dyn Element> {
        let id = self.id(service);
        let already_running = self.panel.is_already_running(service);
        let (dot, _) = phase_colors(phase, already_running, self.appearance.theme());
        let command = service.command_line(&self.ports);
        let command = if service.folder.is_empty() {
            command
        } else {
            format!("{}> {command}", service.folder)
        };
        let mut line = row(8.)
            .with_child(widgets::dot(dot, 8.))
            .with_child(widgets::strong(
                self.appearance,
                service.name.clone(),
                12.,
                self.strong_color(),
            ))
            .with_child(
                Expanded::new(
                    1.,
                    widgets::mono(self.appearance, command, 11., self.muted()),
                )
                .finish(),
            );
        let button = |icon: Icon, label: &str, kind: &'static str, action: EnvironmentsAction| {
            let state = self.panel.mouse(kind, &id);
            if is_narrow {
                widgets::icon_button(self.appearance, icon, state, action, Some(label), false)
            } else {
                let variant = ButtonVariant::Outline;
                widgets::button(self.appearance, Some(icon), label, variant, state, action)
            }
        };
        if let Some(address) = self.open_address(service) {
            line.add_child(button(
                Icon::Globe,
                "Abrir",
                "open-address",
                EnvironmentsAction::OpenAddress(address),
            ));
        }
        if let Some(port) = self.ports.get(&service.name) {
            if self.panel.override_of(self.key.project, service).is_some() {
                line.add_child(widgets::tag(self.appearance, "só agora", Tone::Warn, false));
            }
            line.add_child(widgets::button(
                self.appearance,
                None,
                &format!(":{port}"),
                ButtonVariant::Outline,
                self.panel.mouse("port", &id),
                EnvironmentsAction::EditPort(self.key.clone(), service.name.clone()),
            ));
        }
        if matches!(phase, Some(Phase::Starting | Phase::Ready)) {
            line.add_child(button(
                Icon::Refresh,
                "Reiniciar",
                "restart",
                EnvironmentsAction::Retry(self.key.clone(), service.name.clone()),
            ));
        }
        if phase.is_some_and(Phase::can_stop) && service.runs_as() != ServiceKind::Preparation {
            line.add_child(button(
                Icon::Stop,
                "Parar",
                "stop-service",
                EnvironmentsAction::StopService(self.key.clone(), service.name.clone()),
            ));
        }
        bar(
            Container::new(line.finish()).with_padding_left(6.).finish(),
            BAR_HEIGHT,
            self.appearance,
        )
    }

    /// Strip above the terminal that says what happened and what can be done about it.
    fn notice(
        &self,
        text: String,
        mark: ColorU,
        color: Fill,
        buttons: Vec<Box<dyn Element>>,
    ) -> Box<dyn Element> {
        let theme = self.appearance.theme();
        let mut content =
            column(8.).with_child(widgets::paragraph(self.appearance, text, 12., color));
        if !buttons.is_empty() {
            content.add_child(button_row(buttons));
        }
        Container::new(
            Container::new(padded(content.finish(), 13., 10., 10.))
                .with_border(Border::left(NOTICE_MARK).with_border_fill(Fill::Solid(mark)))
                .finish(),
        )
        .with_background(fg_overlay(theme, 5))
        .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
        .finish()
    }

    fn service_notice(&self, service: &Service, phase: &Phase) -> Option<Box<dyn Element>> {
        let id = self.id(service);
        let has_terminal = self
            .panel
            .run_of(self.key.project, service)
            .is_some_and(|run| run.terminal.is_some());
        let text = phase_label(service, phase);
        let (text, mark, color) = match phase {
            Phase::Waiting
            | Phase::Checking
            | Phase::Starting
            | Phase::Ready
            | Phase::External { .. } => {
                return None;
            }
            // Without a terminal, the space below says it.
            Phase::Stopped if !has_terminal => return None,
            Phase::Stopped => (
                "Parado por você. O resto do ambiente continua.".to_owned(),
                GRAY_DOT,
                self.muted(),
            ),
            Phase::Restarting { attempt, .. } => (
                format!(
                    "Caiu e volta sozinho em instantes, no mesmo terminal (tentativa {attempt} de \
                     {}).",
                    service.restarts
                ),
                AMBER_DOT,
                Fill::Solid(AMBER_TEXT),
            ),
            Phase::Busy { .. } | Phase::DockerClosed | Phase::ContainerStopped { .. } => {
                (text, AMBER_DOT, Fill::Solid(AMBER_TEXT))
            }
            Phase::Failed { .. } => (text, RED_DOT, Fill::Solid(RED_TEXT)),
        };
        let buttons = remedies(self.panel, self.key, service, phase, &id, self.appearance);
        Some(self.notice(text, mark, color, buttons))
    }

    fn without_terminal(&self, service: &Service, phase: Option<&Phase>) -> Box<dyn Element> {
        const SHOWN_LATER: &str = "O terminal aparece quando o comando rodar.";
        let (title, text, button) = match phase {
            None => return self.stopped_environment(),
            Some(Phase::Waiting) if !service.after.is_empty() => (
                format!("{} espera {}", service.name, service.after.join(", ")),
                SHOWN_LATER,
                None,
            ),
            Some(Phase::Waiting) => ("Esperando o container parar".to_owned(), SHOWN_LATER, None),
            Some(Phase::Checking) => ("Conferindo a porta…".to_owned(), SHOWN_LATER, None),
            Some(Phase::Starting) => ("Abrindo o terminal…".to_owned(), "", None),
            Some(Phase::Restarting { .. }) => {
                ("Volta sozinho em instantes".to_owned(), SHOWN_LATER, None)
            }
            Some(Phase::Ready) => (
                "Rodando sem terminal".to_owned(),
                "O terminal que iniciou este container foi fechado. A saída dele está em Logs \
                 juntos.",
                None,
            ),
            Some(Phase::External { program, .. }) => {
                let take_over = (
                    Icon::Refresh,
                    "Encerrar e abrir aqui",
                    EnvironmentsAction::TakeOver(self.key.clone(), service.name.clone()),
                );
                let open = self.open_address(service).map(|address| {
                    (
                        Icon::Globe,
                        "Abrir no navegador",
                        EnvironmentsAction::OpenAddress(address),
                    )
                });
                return self.empty(
                    "Já rodava antes".to_owned(),
                    format!(
                        "{program} foi aberto fora do ambiente, e só mostra a saída onde foi \
                         aberto. Para ver a saída aqui, encerre e abra de novo."
                    ),
                    [take_over].into_iter().chain(open),
                );
            }
            Some(
                Phase::Busy { .. }
                | Phase::DockerClosed
                | Phase::ContainerStopped { .. }
                | Phase::Failed { .. },
            ) => ("Sem terminal por enquanto".to_owned(), SHOWN_LATER, None),
            Some(Phase::Stopped) => (
                "Parado por você".to_owned(),
                "O resto do ambiente continua.",
                Some((
                    Icon::Play,
                    "Iniciar serviço",
                    EnvironmentsAction::Retry(self.key.clone(), service.name.clone()),
                )),
            ),
        };
        self.empty(title, text.to_owned(), button)
    }

    fn stopped_environment(&self) -> Box<dyn Element> {
        let problem = self
            .panel
            .listed(self.key)
            .and_then(|(_, listed)| listed.problem.clone());
        if let Some(problem) = problem {
            return self.empty(
                "Este ambiente tem um problema".to_owned(),
                problem,
                Some((
                    Icon::Pencil,
                    "Editar",
                    EnvironmentsAction::Edit(self.key.clone()),
                )),
            );
        }
        let order: Vec<&str> = self
            .services
            .iter()
            .map(|service| service.name.as_str())
            .collect();
        self.empty(
            "Este ambiente está parado".to_owned(),
            format!("Inicia na ordem: {}", order.join(" → ")),
            Some((
                Icon::Play,
                "Iniciar",
                EnvironmentsAction::Start(self.key.clone()),
            )),
        )
    }

    fn empty(
        &self,
        title: String,
        text: String,
        buttons: impl IntoIterator<Item = (Icon, &'static str, EnvironmentsAction)>,
    ) -> Box<dyn Element> {
        let mut content = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(10.)
            .with_child(widgets::strong(
                self.appearance,
                title,
                13.,
                self.strong_color(),
            ));
        if !text.is_empty() {
            content.add_child(
                ConstrainedBox::new(widgets::paragraph(self.appearance, text, 12., self.muted()))
                    .with_max_width(380.)
                    .finish(),
            );
        }
        let buttons: Vec<Box<dyn Element>> = buttons
            .into_iter()
            .enumerate()
            .map(|(index, (icon, label, action))| {
                let variant = if index == 0 {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Outline
                };
                widgets::button(
                    self.appearance,
                    Some(icon),
                    label,
                    variant,
                    self.panel.mouse("empty", label),
                    action,
                )
            })
            .collect();
        if !buttons.is_empty() {
            content.add_child(button_row(buttons));
        }
        Align::new(padded(content.finish(), 20., 0., 0.)).finish()
    }
}

/// Where the browser finds the service. Databases have a port, but not a page.
fn web_address(service: &Service, ports: &Ports) -> Option<String> {
    service.address(ports).or_else(|| {
        let port = ports.get(&service.name)?;
        (service.runs_as() == ServiceKind::Command && service.ready == Ready::Port)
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
) -> Vec<Box<dyn Element>> {
    let retry = |variant| {
        widgets::button(
            appearance,
            None,
            run_again_label(phase).unwrap_or("Tentar de novo"),
            variant,
            panel.mouse("retry", id),
            EnvironmentsAction::Retry(key.clone(), service.name.clone()),
        )
    };
    match phase {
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
        Phase::ContainerStopped { .. } | Phase::Stopped => vec![retry(ButtonVariant::Primary)],
        Phase::Restarting { .. } => vec![retry(ButtonVariant::Outline)],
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
            buttons
        }
        Phase::Waiting
        | Phase::Checking
        | Phase::Starting
        | Phase::Ready
        | Phase::External { .. } => Vec::new(),
    }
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
