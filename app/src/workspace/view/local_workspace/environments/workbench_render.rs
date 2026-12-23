use kikito_environments::{Detected, Environment, Service, ServiceKind, environment_yaml};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Border, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex, Hoverable,
    MainAxisSize, ParentElement, Wrap,
};
use warpui::platform::Cursor;

use super::super::panel_widgets::{self as widgets, AMBER_TEXT, ButtonVariant, RED_TEXT, Tone};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::render::{boxed, button_row, column, padded, row, spacer};
use super::workbench::{EnvironmentWorkbench, Field, Mode, ReadyKind, WorkbenchAction};
use crate::appearance::Appearance;

const HEADER_HEIGHT: f32 = 44.;
const FORM_WIDTH: f32 = 620.;
const SIDE_WIDTH: f32 = 320.;

pub(super) fn render(
    workbench: &EnvironmentWorkbench,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let (main, side) = match &workbench.mode {
        Mode::Choosing(found) => (
            choosing(workbench, found.as_deref(), appearance, app),
            preview(workbench, appearance),
        ),
        Mode::Editing => (
            editing(workbench, appearance, app),
            preview(workbench, appearance),
        ),
    };
    let form = widgets::scrollable(
        appearance,
        workbench.form_scroll.clone(),
        padded(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_child(
                    warpui::elements::Shrinkable::new(
                        1.,
                        ConstrainedBox::new(main)
                            .with_max_width(FORM_WIDTH)
                            .finish(),
                    )
                    .finish(),
                )
                .finish(),
            20.,
            16.,
            24.,
        ),
    );
    let side = ConstrainedBox::new(
        Container::new(widgets::scrollable(
            appearance,
            workbench.side_scroll.clone(),
            padded(side, 14., 16., 16.),
        ))
        .with_border(Border::left(1.).with_border_fill(theme.outline()))
        .finish(),
    )
    .with_width(SIDE_WIDTH)
    .finish();
    let body = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(Expanded::new(1., form).finish())
        .with_child(side)
        .finish();
    let mut page = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(workbench, appearance));
    if let Some(error) = &workbench.error {
        page.add_child(padded(
            widgets::paragraph(appearance, error, 12., Fill::Solid(RED_TEXT)),
            20.,
            10.,
            0.,
        ));
    }
    page.add_child(Expanded::new(1., body).finish());
    Container::new(page.finish())
        .with_background(theme.surface_1())
        .finish()
}

fn header(workbench: &EnvironmentWorkbench, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let title = if workbench.is_new() {
        "Novo ambiente"
    } else {
        "Editar ambiente"
    };
    let mut line = row(8.)
        .with_child(sized_icon(
            Icon::Rocket,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            title,
            13.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            workbench.project_name.clone(),
            12.,
            theme.sub_text_color(background),
        ))
        .with_child(spacer());
    if workbench.deleting {
        line.add_child(widgets::label(
            appearance,
            "Excluir este ambiente?",
            12.,
            theme.main_text_color(background),
        ));
        line.add_child(widgets::button(
            appearance,
            None,
            "Excluir",
            ButtonVariant::Danger,
            workbench.mouse("header", "confirm-delete"),
            WorkbenchAction::ConfirmDelete,
        ));
        line.add_child(widgets::button(
            appearance,
            None,
            "Manter",
            ButtonVariant::Outline,
            workbench.mouse("header", "keep"),
            WorkbenchAction::CancelDelete,
        ));
    } else {
        if !workbench.is_new() {
            line.add_child(widgets::button(
                appearance,
                None,
                "Excluir",
                ButtonVariant::Naked,
                workbench.mouse("header", "delete"),
                WorkbenchAction::AskDelete,
            ));
        }
        line.add_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Outline,
            workbench.mouse("header", "cancel"),
            WorkbenchAction::Close,
        ));
        line.add_child(widgets::button(
            appearance,
            None,
            "Salvar ambiente",
            ButtonVariant::Primary,
            workbench.mouse("header", "save"),
            WorkbenchAction::Save,
        ));
    }
    ConstrainedBox::new(
        Container::new(line.finish())
            .with_padding_left(20.)
            .with_padding_right(14.)
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

/// Input under its name, with an optional explanation below.
fn labeled(
    workbench: &EnvironmentWorkbench,
    field: Field,
    name: &str,
    hint: Option<&str>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let input = workbench.field(field);
    let mut content = column(4.)
        .with_child(widgets::label(
            appearance,
            name,
            11.,
            theme.sub_text_color(theme.surface_1()),
        ))
        .with_child(widgets::field(appearance, input, input.is_focused(app)));
    if let Some(hint) = hint {
        content.add_child(hint_text(hint, appearance));
    }
    content.finish()
}

fn hint_text(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    widgets::paragraph(
        appearance,
        text,
        11.,
        theme.hint_text_color(theme.surface_1()),
    )
}

/// Choices side by side, going on to the next line when they don't fit.
fn choices(
    name: &str,
    options: Vec<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    column(4.)
        .with_child(widgets::label(
            appearance,
            name,
            11.,
            theme.sub_text_color(theme.surface_1()),
        ))
        .with_child(
            Wrap::row()
                .with_spacing(6.)
                .with_run_spacing(6.)
                .with_children(options)
                .finish(),
        )
        .finish()
}

fn environment_fields(
    workbench: &EnvironmentWorkbench,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    column(12.)
        .with_child(labeled(
            workbench,
            Field::EnvironmentName,
            "Nome do ambiente",
            None,
            appearance,
            app,
        ))
        .finish()
}

fn choosing(
    workbench: &EnvironmentWorkbench,
    found: Option<&[Detected]>,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut content = column(14.).with_child(environment_fields(workbench, appearance, app));
    match found {
        None => content.add_child(widgets::label(
            appearance,
            "Procurando serviços na pasta do projeto…",
            12.,
            theme.sub_text_color(background),
        )),
        Some([]) => content.add_child(widgets::paragraph(
            appearance,
            "Não achei Docker Compose nem scripts de início nesta pasta. Busque em outra pasta, \
             monte do zero ou peça ao Claude.",
            12.,
            theme.sub_text_color(background),
        )),
        Some(found) => {
            let mut list = column(6.).with_child(widgets::label(
                appearance,
                "Achei estes serviços. Escolha os que iniciam juntos.",
                12.,
                theme.sub_text_color(background),
            ));
            for (index, item) in found.iter().enumerate() {
                list.add_child(detected_row(workbench, index, item, appearance));
            }
            content.add_child(list.finish());
        }
    }
    content.add_child(button_row(vec![
        widgets::button(
            appearance,
            None,
            "Buscar em outra pasta",
            ButtonVariant::Outline,
            workbench.mouse("choose", "folder"),
            WorkbenchAction::SearchOtherFolder,
        ),
        widgets::button(
            appearance,
            None,
            if found.is_some_and(|found| found.iter().any(|item| item.selected)) {
                "Ajustar detalhes"
            } else {
                "Montar do zero"
            },
            ButtonVariant::Outline,
            workbench.mouse("choose", "scratch"),
            WorkbenchAction::FromScratch,
        ),
        widgets::button(
            appearance,
            None,
            "Pedir ao Claude",
            ButtonVariant::Naked,
            workbench.mouse("choose", "claude"),
            WorkbenchAction::AskClaude,
        ),
    ]));
    content.finish()
}

fn detected_row(
    workbench: &EnvironmentWorkbench,
    index: usize,
    item: &Detected,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let service = &item.service;
    let folder = if service.folder.is_empty() {
        String::new()
    } else {
        format!("{}> ", service.folder)
    };
    let mut titles = column(2.)
        .with_child(widgets::strong(
            appearance,
            service.name.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::mono(
            appearance,
            format!("{folder}{}", service.command),
            11.,
            theme.sub_text_color(background),
        ));
    if let Some(note) = &item.note {
        titles.add_child(widgets::label(
            appearance,
            note.clone(),
            11.,
            Fill::Solid(AMBER_TEXT),
        ));
    }
    let titles = titles.finish();
    let kind = widgets::tag(appearance, service.kind.label(), Tone::Neutral, false);
    let port = service.port.map(|port| {
        widgets::label(
            appearance,
            format!(":{port}"),
            12.,
            theme.main_text_color(background),
        )
    });
    let check = check_box(item.selected, appearance);
    let border = if item.selected {
        theme.accent()
    } else {
        theme.outline()
    };
    Hoverable::new(workbench.mouse("detected", &index.to_string()), move |_| {
        let mut line = row(10.)
            .with_child(check)
            .with_child(Expanded::new(1., titles).finish())
            .with_child(kind);
        if let Some(port) = port {
            line.add_child(port);
        }
        Container::new(line.finish())
            .with_uniform_padding(10.)
            .with_border(Border::all(1.).with_border_fill(border))
            .with_corner_radius(radius(6.))
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(WorkbenchAction::ToggleDetected(index)))
    .finish()
}

fn check_box(on: bool, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut mark = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center);
    if on {
        mark.add_child(sized_icon(
            Icon::Check,
            theme.main_text_color(theme.accent()),
            12.,
        ));
    }
    let mut container = Container::new(mark.finish())
        .with_uniform_padding(1.)
        .with_border(Border::all(1.).with_border_fill(if on {
            theme.accent()
        } else {
            fg_overlay(theme, 40)
        }))
        .with_corner_radius(radius(3.));
    if on {
        container = container.with_background(theme.accent());
    }
    ConstrainedBox::new(container.finish())
        .with_width(16.)
        .with_height(16.)
        .finish()
}

fn editing(
    workbench: &EnvironmentWorkbench,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let mut tabs: Vec<Box<dyn Element>> = workbench
        .draft
        .services
        .iter()
        .enumerate()
        .map(|(index, service)| {
            let name = if service.name.is_empty() {
                "Sem nome"
            } else {
                &service.name
            };
            widgets::toggle_pill(
                appearance,
                name,
                index == workbench.selected,
                workbench.mouse("service", &index.to_string()),
                WorkbenchAction::SelectService(index),
            )
        })
        .collect();
    tabs.push(widgets::button(
        appearance,
        Some(Icon::Plus),
        "Serviço",
        ButtonVariant::Naked,
        workbench.mouse("service", "add"),
        WorkbenchAction::AddService,
    ));
    let mut content = column(14.)
        .with_child(environment_fields(workbench, appearance, app))
        .with_child(labeled(
            workbench,
            Field::EnvironmentInstructions,
            "Instruções",
            Some("Aparecem no painel, para quem for iniciar."),
            appearance,
            app,
        ))
        .with_child(choices("Serviços", tabs, appearance));
    if let Some(service) = workbench.service() {
        content.add_child(boxed(
            service_form(workbench, service, appearance, app),
            appearance,
        ));
    }
    content.finish()
}

fn service_form(
    workbench: &EnvironmentWorkbench,
    service: &Service,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let kinds = ServiceKind::ALL
        .into_iter()
        .map(|kind| {
            widgets::toggle_pill(
                appearance,
                kind.label(),
                service.kind == kind,
                workbench.mouse("kind", kind.label()),
                WorkbenchAction::SetKind(kind),
            )
        })
        .collect();
    let ready_kind = ReadyKind::of(&service.ready);
    let ready = ReadyKind::options(service.kind)
        .iter()
        .map(|kind| {
            widgets::toggle_pill(
                appearance,
                kind.label(),
                ready_kind == *kind,
                workbench.mouse("ready", kind.label()),
                WorkbenchAction::SetReady(*kind),
            )
        })
        .collect();
    let others: Vec<Box<dyn Element>> = workbench
        .draft
        .services
        .iter()
        .enumerate()
        .filter(|(index, other)| *index != workbench.selected && !other.name.is_empty())
        .map(|(_, other)| {
            widgets::toggle_pill(
                appearance,
                &other.name,
                service.after.contains(&other.name),
                workbench.mouse("after", &other.name),
                WorkbenchAction::ToggleAfter(other.name.clone()),
            )
        })
        .collect();
    let two = |left: Box<dyn Element>, right: Box<dyn Element>| {
        Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(12.)
            .with_child(Expanded::new(1., left).finish())
            .with_child(Expanded::new(1., right).finish())
            .finish()
    };
    let field = |field, name, hint| labeled(workbench, field, name, hint, appearance, app);
    let mut form = column(12.)
        .with_child(field(Field::ServiceName, "Nome", None))
        .with_child(choices("Tipo", kinds, appearance))
        .with_child(field(
            Field::Command,
            "Comando",
            Some("{porta} vira a porta deste serviço; {Outro.porta}, a de outro."),
        ))
        .with_child(two(
            field(Field::Folder, "Pasta dentro do projeto", None),
            field(Field::Port, "Porta", None),
        ));
    if !others.is_empty() {
        form.add_child(choices("Começa depois de", others, appearance));
    }
    form.add_child(choices("Está pronto quando", ready, appearance));
    let timeout = field(Field::Timeout, "Espera até (segundos)", None);
    form.add_child(if ready_kind == ReadyKind::Address {
        two(field(Field::Address, "Endereço", None), timeout)
    } else {
        two(timeout, Flex::row().finish())
    });
    form.add_child(variables(workbench, service, appearance, app));
    form.add_child(field(
        Field::ServiceInstructions,
        "Instruções do serviço",
        None,
    ));
    form.add_child(button_row(vec![widgets::button(
        appearance,
        Some(Icon::Trash),
        "Tirar serviço",
        ButtonVariant::Naked,
        workbench.mouse("service", "remove"),
        WorkbenchAction::RemoveService,
    )]));
    form.finish()
}

fn variables(
    workbench: &EnvironmentWorkbench,
    service: &Service,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.background();
    let mut content = column(6.).with_child(widgets::label(
        appearance,
        "Variáveis",
        11.,
        theme.sub_text_color(background),
    ));
    for (name, value) in &service.variables {
        content.add_child(
            row(6.)
                .with_child(
                    Expanded::new(
                        1.,
                        widgets::mono(
                            appearance,
                            format!("{name}={value}"),
                            11.,
                            theme.main_text_color(background),
                        ),
                    )
                    .finish(),
                )
                .with_child(widgets::icon_button(
                    appearance,
                    Icon::Pencil,
                    workbench.mouse("edit-variable", name),
                    WorkbenchAction::EditVariable(name.clone()),
                    Some("Editar"),
                    false,
                ))
                .with_child(widgets::icon_button(
                    appearance,
                    Icon::X,
                    workbench.mouse("remove-variable", name),
                    WorkbenchAction::RemoveVariable(name.clone()),
                    Some("Tirar"),
                    false,
                ))
                .finish(),
        );
    }
    let input = |field| {
        let input = workbench.field(field);
        Expanded::new(1., widgets::field(appearance, input, input.is_focused(app))).finish()
    };
    content.add_child(
        row(6.)
            .with_child(input(Field::VariableName))
            .with_child(input(Field::VariableValue))
            .with_child(widgets::button(
                appearance,
                None,
                "Adicionar",
                ButtonVariant::Outline,
                workbench.mouse("variable", "add"),
                WorkbenchAction::AddVariable,
            ))
            .finish(),
    );
    let ports: Vec<Box<dyn Element>> = workbench
        .draft
        .services
        .iter()
        .enumerate()
        .filter(|(_, other)| other.port.is_some() && !other.name.is_empty())
        .map(|(index, other)| {
            let token = if index == workbench.selected {
                "{porta}".to_owned()
            } else {
                format!("{{{}.porta}}", other.name)
            };
            widgets::toggle_pill(
                appearance,
                &token,
                false,
                workbench.mouse("token", &token),
                WorkbenchAction::InsertPort(token.clone()),
            )
        })
        .collect();
    if !ports.is_empty() {
        content.add_child(choices("Inserir porta no valor", ports, appearance));
    }
    content.finish()
}

fn preview(workbench: &EnvironmentWorkbench, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let environment = workbench.result();
    let mut content = column(8.).with_child(widgets::strong(
        appearance,
        "Ordem de início",
        12.,
        theme.main_text_color(background),
    ));
    content.add_child(order(&environment, appearance));
    content.add_child(widgets::strong(
        appearance,
        "Arquivo",
        12.,
        theme.main_text_color(background),
    ));
    content.add_child(hint_text(
        ".kikito/ambientes.yaml, no projeto. Quem clonar o projeto recebe junto.",
        appearance,
    ));
    let mut lines = column(1.);
    for line in environment_yaml(&environment).lines() {
        lines.add_child(widgets::mono(
            appearance,
            line,
            11.,
            theme.sub_text_color(theme.background()),
        ));
    }
    content.add_child(boxed(lines.finish(), appearance));
    content.finish()
}

fn order(environment: &Environment, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let services = match environment.start_order() {
        Ok(services) => services,
        Err(error) => {
            return widgets::paragraph(
                appearance,
                format!("{error:#}"),
                11.,
                Fill::Solid(RED_TEXT),
            );
        }
    };
    if services.is_empty() {
        return hint_text("Nenhum serviço escolhido.", appearance);
    }
    let mut list = column(3.);
    for (index, service) in services.into_iter().enumerate() {
        let after = if service.after.is_empty() {
            String::new()
        } else {
            format!(" · depois de {}", service.after.join(", "))
        };
        list.add_child(widgets::label(
            appearance,
            format!("{}. {}{after}", index + 1, service.name),
            12.,
            theme.sub_text_color(background),
        ));
    }
    list.finish()
}
