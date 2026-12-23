//! The container detail that replaces the list when a card is double-clicked.

use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Border, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex, MainAxisSize,
    ParentElement, Shrinkable,
};

use super::super::panel_widgets::{self as widgets, AMBER_DOT, ButtonVariant, GREEN_DOT, Tone};
use super::render::{action_buttons, empty_log_text, log_box, remove_confirmation, state_colors};
use super::{ContainersAction, ContainersPanel, DetailState, DetailTab};
use crate::appearance::Appearance;
use crate::containers::{
    ContainerRow, Health, ProjectRef, health_from_status, is_secret_key, status_label,
};

pub(super) fn render(
    panel: &ContainersPanel,
    detail: &DetailState,
    row: &ContainerRow,
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut tabs = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(2.);
    for tab in DetailTab::ALL {
        tabs.add_child(widgets::detail_tab(
            appearance,
            tab.label(),
            detail.tab == tab,
            panel.mouse("detail-tab", tab.label()),
            ContainersAction::SetDetailTab(tab),
        ));
    }
    let tabs = Container::new(tabs.finish())
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
        .finish();
    let content: Box<dyn Element> = match detail.tab {
        DetailTab::Logs => logs_tab(panel, row, appearance, app),
        DetailTab::Terminal => scrolled(panel, appearance, terminal_tab(panel, row, appearance)),
        DetailTab::Environment => scrolled(
            panel,
            appearance,
            environment_tab(panel, detail, appearance),
        ),
        DetailTab::Ports => scrolled(panel, appearance, ports_tab(panel, detail, appearance)),
        DetailTab::Resources => {
            scrolled(panel, appearance, resources_tab(panel, detail, appearance))
        }
        DetailTab::Health => scrolled(panel, appearance, health_tab(detail, appearance)),
    };
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, detail, row, selected, appearance))
        .with_child(tabs)
        .with_child(
            Expanded::new(
                1.,
                Container::new(content)
                    .with_padding_left(14.)
                    .with_padding_right(14.)
                    .with_padding_top(12.)
                    .with_padding_bottom(12.)
                    .finish(),
            )
            .finish(),
        )
        .finish()
}

fn scrolled(
    panel: &ContainersPanel,
    appearance: &Appearance,
    content: Box<dyn Element>,
) -> Box<dyn Element> {
    widgets::scrollable(appearance, panel.detail_scroll.clone(), content)
}

fn header(
    panel: &ContainersPanel,
    detail: &DetailState,
    row: &ContainerRow,
    selected: Option<&ProjectRef>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let container = &row.container;
    let (dot_color, _) = state_colors(container.state, panel.pending.get(&container.id).copied());
    let mut name_row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(widgets::icon_button(
            appearance,
            Icon::ArrowLeft,
            panel.mouse("detail", "back"),
            ContainersAction::CloseDetail,
            Some("Voltar à lista"),
            false,
        ))
        .with_child(widgets::dot(dot_color.into(), 10.))
        .with_child(
            Shrinkable::new(
                1.,
                widgets::strong(
                    appearance,
                    container.name.clone(),
                    15.,
                    theme.main_text_color(background),
                ),
            )
            .finish(),
        );
    if let Some(health) = health_from_status(&container.status) {
        let tone = match health {
            Health::Healthy => Tone::Ok,
            Health::Starting => Tone::Warn,
            Health::Unhealthy => Tone::Danger,
        };
        name_row.add_child(widgets::tag(appearance, health.label(), tone, false));
    }
    let origin = match &container.compose_project {
        Some(compose) => format!("compose · {compose}"),
        None => row.via_label(),
    };
    name_row.add_child(widgets::tag(appearance, &origin, Tone::Neutral, false));
    name_row.add_child(Expanded::new(1., Flex::row().finish()).finish());

    let short_id: String = container.id.chars().take(12).collect();
    let mut facts = vec![
        container.image.clone(),
        format!("id {short_id}"),
        status_label(container.state, &container.status),
    ];
    if let Some(Ok(details)) = &detail.details
        && details.restart_count > 0
    {
        facts.push(match details.restart_count {
            1 => "1 reinício".to_owned(),
            count => format!("{count} reinícios"),
        });
    }

    let mut actions = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(Expanded::new(1., Flex::row().finish()).finish());
    let belongs_here = selected.is_some() && row.project_id() == selected.map(|project| project.id);
    if belongs_here {
        actions.add_child(widgets::button(
            appearance,
            None,
            "Tirar do projeto",
            ButtonVariant::Naked,
            panel.mouse("detail-unlink", &container.id),
            ContainersAction::Unlink(container.id.clone()),
        ));
    } else if row.project.is_none()
        && let Some(project) = selected
    {
        actions.add_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            &format!("Vincular a {}", project.name),
            ButtonVariant::Naked,
            panel.mouse("detail-link", &container.id),
            ContainersAction::Link(container.id.clone()),
        ));
    }
    actions.add_child(action_buttons(panel, row, appearance));

    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(name_row.finish())
        .with_child(
            Container::new(widgets::mono(
                appearance,
                facts.join(" · "),
                11.,
                theme.hint_text_color(background),
            ))
            .with_padding_left(32.)
            .finish(),
        )
        .with_child(actions.finish());
    if panel.confirm_remove.as_deref() == Some(container.id.as_str()) {
        column.add_child(remove_confirmation(panel, &container.name, appearance));
    }
    if let Some(failure) = panel.failures.get(&container.id) {
        column.add_child(widgets::paragraph(
            appearance,
            failure.message.clone(),
            12.,
            Fill::Solid(widgets::RED_TEXT),
        ));
    }
    Container::new(column.finish())
        .with_padding_left(8.)
        .with_padding_right(10.)
        .with_padding_top(10.)
        .with_padding_bottom(10.)
        .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
        .finish()
}

fn logs_tab(
    panel: &ContainersPanel,
    row: &ContainerRow,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let input = ConstrainedBox::new(widgets::text_input(
        appearance,
        &panel.log_filter_input,
        panel.log_filter_input.is_focused(app),
    ))
    .with_height(26.)
    .finish();
    let toolbar = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(Expanded::new(1., input).finish())
        .with_child(widgets::toggle_pill(
            appearance,
            "Seguir",
            panel.follow,
            panel.mouse("logs", "follow"),
            ContainersAction::ToggleFollow,
        ))
        .with_child(widgets::toggle_pill(
            appearance,
            "Só erros",
            panel.errors_only,
            panel.mouse("logs", "errors"),
            ContainersAction::ToggleErrorsOnly,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Enviar para o chat",
            ButtonVariant::Naked,
            panel.mouse("logs", "chat"),
            ContainersAction::SendLogsToChat,
        ))
        .finish();
    Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(10.)
        .with_child(toolbar)
        .with_child(
            Expanded::new(
                1.,
                log_box(panel, appearance, empty_log_text(panel, Some(row))),
            )
            .finish(),
        )
        .finish()
}

fn section(appearance: &Appearance, intro: &str, rows: Vec<Box<dyn Element>>) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(widgets::paragraph(
            appearance,
            intro.to_owned(),
            12.,
            theme.sub_text_color(theme.surface_1()),
        ));
    for row in rows {
        column.add_child(row);
    }
    column.finish()
}

fn placeholder(appearance: &Appearance, text: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    widgets::label(
        appearance,
        text,
        12.,
        theme.hint_text_color(theme.surface_1()),
    )
}

fn terminal_tab(
    panel: &ContainersPanel,
    row: &ContainerRow,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let name = row.container.name.clone();
    let command = format!("docker exec -it {name} sh");
    let mut rows = vec![widgets::outlined_row(
        appearance,
        widgets::mono(
            appearance,
            command.clone(),
            12.,
            appearance
                .theme()
                .main_text_color(appearance.theme().surface_1()),
        ),
    )];
    let mut buttons = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(8.);
    if row.container.state.is_active() {
        buttons.add_child(widgets::button(
            appearance,
            Some(Icon::Terminal),
            "Abrir sh no terminal",
            ButtonVariant::Primary,
            panel.mouse("terminal", "open"),
            ContainersAction::OpenShell(name),
        ));
    }
    buttons.add_child(widgets::button(
        appearance,
        Some(Icon::Copy),
        "Copiar comando",
        ButtonVariant::Outline,
        panel.mouse("terminal", "copy"),
        ContainersAction::Copy(command),
    ));
    rows.push(buttons.finish());
    let intro = if row.container.state.is_active() {
        "O shell dentro do container (docker exec) roda no terminal ativo do projeto."
    } else {
        "Inicie o container para abrir um shell dentro dele."
    };
    section(appearance, intro, rows)
}

fn environment_tab(
    panel: &ContainersPanel,
    detail: &DetailState,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let rows = match &detail.details {
        None => vec![placeholder(appearance, "Lendo o container…")],
        Some(Err(error)) => vec![placeholder(appearance, error)],
        Some(Ok(details)) if details.env.is_empty() => {
            vec![placeholder(appearance, "Nenhuma variável de ambiente.")]
        }
        Some(Ok(details)) => details
            .env
            .iter()
            .map(|(key, value)| {
                let secret = is_secret_key(key);
                let revealed = detail.revealed.contains(key);
                let shown = if secret && !revealed {
                    "••••••••".to_owned()
                } else {
                    value.clone()
                };
                let mut row = Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_spacing(10.)
                    .with_child(
                        ConstrainedBox::new(widgets::mono(
                            appearance,
                            key.clone(),
                            12.,
                            theme.main_text_color(background),
                        ))
                        .with_width(170.)
                        .finish(),
                    )
                    .with_child(
                        Expanded::new(
                            1.,
                            widgets::mono(appearance, shown, 12., theme.sub_text_color(background)),
                        )
                        .finish(),
                    );
                if secret {
                    row.add_child(widgets::button(
                        appearance,
                        None,
                        if revealed { "ocultar" } else { "revelar" },
                        ButtonVariant::Naked,
                        panel.mouse("env-secret", key),
                        ContainersAction::ToggleSecret(key.clone()),
                    ));
                }
                widgets::outlined_row(appearance, row.finish())
            })
            .collect(),
    };
    section(
        appearance,
        "Variáveis do container. Segredos ficam mascarados até você revelar.",
        rows,
    )
}

fn ports_tab(
    panel: &ContainersPanel,
    detail: &DetailState,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut rows = Vec::new();
    match &detail.details {
        None => rows.push(placeholder(appearance, "Lendo o container…")),
        Some(Err(error)) => rows.push(placeholder(appearance, error)),
        Some(Ok(details)) => {
            if details.ports.is_empty() {
                rows.push(placeholder(appearance, "Nenhuma porta publicada."));
            }
            for port in &details.ports {
                let url = format!("http://{}", port.local_address());
                rows.push(widgets::outlined_row(
                    appearance,
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(10.)
                        .with_child(widgets::pill(appearance, &port.label(), true))
                        .with_child(Expanded::new(1., Flex::row().finish()).finish())
                        .with_child(widgets::button(
                            appearance,
                            Some(Icon::Copy),
                            "Copiar URL",
                            ButtonVariant::Naked,
                            panel.mouse("port-copy", &port.label()),
                            ContainersAction::Copy(url),
                        ))
                        .finish(),
                ));
            }
            rows.push(widgets::overline(appearance, "Volumes"));
            if details.mounts.is_empty() {
                rows.push(placeholder(appearance, "Nenhum volume montado."));
            }
            for mount in &details.mounts {
                let destination = if mount.kind == "bind" {
                    format!("→ {} (bind)", mount.destination)
                } else {
                    format!("→ {}", mount.destination)
                };
                rows.push(widgets::outlined_row(
                    appearance,
                    Flex::row()
                        .with_main_axis_size(MainAxisSize::Max)
                        .with_cross_axis_alignment(CrossAxisAlignment::Center)
                        .with_spacing(10.)
                        .with_child(
                            Shrinkable::new(
                                1.,
                                widgets::mono(
                                    appearance,
                                    mount.source.clone(),
                                    12.,
                                    theme.main_text_color(background),
                                ),
                            )
                            .finish(),
                        )
                        .with_child(
                            Shrinkable::new(
                                1.,
                                widgets::mono(
                                    appearance,
                                    destination,
                                    11.,
                                    theme.hint_text_color(background),
                                ),
                            )
                            .finish(),
                        )
                        .finish(),
                ));
            }
        }
    }
    section(
        appearance,
        "Portas publicadas e volumes montados. Copie a URL para abrir no navegador.",
        rows,
    )
}

fn resources_tab(
    panel: &ContainersPanel,
    detail: &DetailState,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut rows = Vec::new();
    match &detail.stats {
        None => rows.push(placeholder(appearance, "Medindo…")),
        Some(Err(error)) => rows.push(placeholder(appearance, error)),
        Some(Ok(stats)) => {
            for (title, value, note) in [
                ("CPU", stats.cpu.as_str(), String::new()),
                (
                    "Memória",
                    stats.memory.as_str(),
                    format!("{} do limite", stats.memory_percent),
                ),
                ("Rede", stats.network.as_str(), "entrada / saída".to_owned()),
                (
                    "Disco",
                    stats.block.as_str(),
                    "leitura / escrita".to_owned(),
                ),
                ("Processos", stats.pids.as_str(), String::new()),
            ] {
                let mut column = Flex::column()
                    .with_main_axis_size(MainAxisSize::Min)
                    .with_cross_axis_alignment(CrossAxisAlignment::Start)
                    .with_spacing(4.)
                    .with_child(widgets::overline(appearance, title))
                    .with_child(widgets::strong(
                        appearance,
                        value.to_owned(),
                        18.,
                        theme.main_text_color(background),
                    ));
                if !note.is_empty() {
                    column.add_child(widgets::label(
                        appearance,
                        note,
                        11.,
                        theme.hint_text_color(background),
                    ));
                }
                rows.push(widgets::outlined_row(appearance, column.finish()));
            }
        }
    }
    rows.push(widgets::button(
        appearance,
        Some(Icon::Refresh),
        "Medir de novo",
        ButtonVariant::Outline,
        panel.mouse("stats", "refresh"),
        ContainersAction::RefreshStats,
    ));
    section(appearance, "Uso atual do container (docker stats).", rows)
}

fn health_tab(detail: &DetailState, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut rows = Vec::new();
    let intro = match &detail.details {
        None => {
            rows.push(placeholder(appearance, "Lendo o container…"));
            "Healthcheck do container.".to_owned()
        }
        Some(Err(error)) => {
            rows.push(placeholder(appearance, error));
            "Healthcheck do container.".to_owned()
        }
        Some(Ok(details)) => {
            if let Some(error) = &details.error {
                rows.push(widgets::paragraph(
                    appearance,
                    format!("Último erro do Docker: {error}"),
                    12.,
                    Fill::Solid(widgets::RED_TEXT),
                ));
            }
            match &details.health {
                Some(health) => {
                    for check in &health.checks {
                        let color = if check.exit_code == 0 {
                            GREEN_DOT
                        } else {
                            AMBER_DOT
                        };
                        let at = check.at.get(11..19).map_or(check.at.clone(), str::to_owned);
                        rows.push(widgets::outlined_row(
                            appearance,
                            Flex::row()
                                .with_main_axis_size(MainAxisSize::Max)
                                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                                .with_spacing(10.)
                                .with_child(widgets::dot(color, 8.))
                                .with_child(widgets::mono(
                                    appearance,
                                    at,
                                    12.,
                                    theme.main_text_color(background),
                                ))
                                .with_child(
                                    Expanded::new(
                                        1.,
                                        widgets::label(
                                            appearance,
                                            check
                                                .output
                                                .lines()
                                                .next()
                                                .unwrap_or_default()
                                                .to_owned(),
                                            12.,
                                            theme.sub_text_color(background),
                                        ),
                                    )
                                    .finish(),
                                )
                                .finish(),
                        ));
                    }
                    match &health.test {
                        Some(test) => format!("Healthcheck: {test}"),
                        None => "Healthcheck do container.".to_owned(),
                    }
                }
                None => {
                    rows.push(placeholder(
                        appearance,
                        "Este container não tem healthcheck configurado.",
                    ));
                    "Healthcheck do container.".to_owned()
                }
            }
        }
    };
    if let Some(Ok(details)) = &detail.details
        && !details.compose_depends_on.is_empty()
    {
        rows.push(widgets::overline(appearance, "Depende de"));
        let mut pills = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(6.);
        for service in &details.compose_depends_on {
            pills.add_child(widgets::pill(appearance, service, false));
        }
        rows.push(pills.finish());
    }
    section(appearance, &intro, rows)
}
