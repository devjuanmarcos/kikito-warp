use std::path::Path;

use chrono::{DateTime, Local};
use kikito_conversation::{
    Dialog, PermissionMode, SessionStatus, Step, StepKind, StepState, Window, summary,
};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::{
    Align, Border, ChildAnchor, ConstrainedBox, Container, CrossAxisAlignment, Dismiss, Element,
    Expanded, Flex, FormattedTextElement, Hoverable, HyperlinkUrl, MainAxisAlignment, MainAxisSize,
    OffsetPositioning, ParentAnchor, ParentElement, ParentOffsetBounds, Shrinkable,
    SizeConstraintCondition, SizeConstraintSwitch, Stack, Text,
};
use warpui::geometry::vector::vec2f;
use warpui::platform::Cursor;
use warpui::presenter::ChildView;
use warpui::{AppContext, SingletonEntity as _};

use super::super::panel_widgets::{
    self as widgets, AMBER_TEXT, ButtonVariant, GREEN_TEXT, RED_TEXT,
};
use super::super::ws_style::{
    TooltipSide, fg_overlay, neutral, radius, sized_icon, tooltip, with_tooltip,
};
use super::reader::Entry;
use super::{ConversationAction as Action, ConversationView, Menu, SEARCH_ATTEMPTS};
use crate::appearance::Appearance;
use crate::ui_components::kikito_style::ghost_background;

const HEADER_HEIGHT: f32 = 40.;
const BUTTON_SIZE: f32 = 32.;
/// Below this the labels of the controls do not fit beside the send button.
const COMPACT_WIDTH: f32 = 560.;
const ON_ACCENT: ColorU = ColorU {
    r: 3,
    g: 19,
    b: 24,
    a: 255,
};
const COLUMN_WIDTH: f32 = 744.;
const TEXT_SIZE: f32 = 14.;
const WARNING_PERCENTAGE: f64 = 80.;

const MODELS: [(&str, &str); 4] = [
    ("Opus", "/model opus"),
    ("Sonnet", "/model sonnet"),
    ("Haiku", "/model haiku"),
    ("Fable", "/model fable"),
];
const EFFORTS: [(&str, &str); 5] = [
    ("Baixo", "low"),
    ("Médio", "medium"),
    ("Alto", "high"),
    ("Muito alto", "xhigh"),
    ("Máximo", "max"),
];

pub(super) fn render(view: &ConversationView, app: &AppContext) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let header = header(view, appearance);
    if !view.is_chat() {
        return header;
    }
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header)
        .with_child(Expanded::new(1., body(view, appearance)).finish());
    if let Some(dialog) = &view.dialog {
        column.add_child(centered_column(request(view, dialog, appearance)));
    } else if view.content.status() == SessionStatus::Waiting && view.answered.is_none() {
        column.add_child(centered_column(waiting(view, appearance)));
    }
    if let Some(warning) = limit_warning(view.content.limits.five_hour) {
        column.add_child(centered_column(note(
            appearance,
            &warning,
            Fill::Solid(AMBER_TEXT),
        )));
    }
    if let Some(notice) = &view.notice {
        let color = appearance
            .theme()
            .sub_text_color(appearance.theme().background());
        column.add_child(centered_column(note(appearance, notice, color)));
    }
    column.add_child(centered_column(message_box(view, appearance)));
    Container::new(column.finish())
        .with_background(appearance.theme().background())
        .finish()
}

fn row() -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
}

fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

fn centered_column(content: Box<dyn Element>) -> Box<dyn Element> {
    let content = Container::new(content)
        .with_padding_left(24.)
        .with_padding_right(24.)
        .finish();
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::Center)
        .with_child(
            Shrinkable::new(
                1.,
                ConstrainedBox::new(content)
                    .with_max_width(COLUMN_WIDTH)
                    .finish(),
            )
            .finish(),
        )
        .finish()
}

fn note(appearance: &Appearance, text: &str, color: Fill) -> Box<dyn Element> {
    Container::new(widgets::paragraph(appearance, text, 12., color))
        .with_padding_top(4.)
        .with_padding_bottom(4.)
        .finish()
}

fn header(view: &ConversationView, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let modes = Container::new(
        Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_spacing(2.)
            .with_child(widgets::segment_with_icon(
                appearance,
                Some(Icon::Terminal),
                "Terminal",
                !view.is_chat(),
                view.mouse("mode", "terminal"),
                Action::ShowTerminal,
            ))
            .with_child(widgets::segment_with_icon(
                appearance,
                Some(Icon::MessageText),
                "Conversa",
                view.is_chat(),
                view.mouse("mode", "chat"),
                Action::ShowChat,
            ))
            .finish(),
    )
    .with_uniform_padding(1.)
    .with_corner_radius(radius(6.))
    .with_border(Border::all(1.).with_border_fill(theme.outline()))
    .finish();
    let session = view.content.session.as_ref();
    let place = widgets::label(
        appearance,
        place(
            session.and_then(|session| session.folder.as_deref()),
            view.content.branch.as_deref(),
        ),
        12.,
        theme.sub_text_color(theme.surface_1()),
    );
    let row = row()
        .with_child(widgets::dot(GREEN_TEXT, 8.))
        .with_child(widgets::strong(
            appearance,
            "Claude",
            13.,
            theme.main_text_color(theme.surface_1()),
        ))
        .with_child(Expanded::new(1., place).finish())
        .with_child(modes)
        .finish();
    ConstrainedBox::new(
        Container::new(row)
            .with_padding_left(14.)
            .with_padding_right(10.)
            .with_background(theme.surface_1())
            .with_border(Border::bottom(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn body(view: &ConversationView, appearance: &Appearance) -> Box<dyn Element> {
    let content = &view.content;
    if content.unrecognized {
        return message(
            view,
            appearance,
            "Não consegui ler esta conversa",
            "Esta versão do Claude Code grava o histórico de outro jeito. O Claude continua \
             funcionando no terminal.",
        );
    }
    if content.session.is_none() {
        return if view.searches <= SEARCH_ATTEMPTS {
            loading(appearance)
        } else {
            message(
                view,
                appearance,
                "Não encontrei a conversa",
                "O Claude deste terminal não informou qual é a sessão dele. Isso acontece em \
                 versões antigas do Claude Code e dentro do WSL.",
            )
        };
    }
    if !content.started && content.queued.is_empty() {
        let theme = appearance.theme();
        return Align::new(widgets::label(
            appearance,
            "Conversa nova. Escreva abaixo para começar.",
            TEXT_SIZE,
            theme.sub_text_color(theme.background()),
        ))
        .finish();
    }
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(16.);
    let hidden = content.entries.len().saturating_sub(view.shown);
    if hidden > 0 {
        column.add_child(centered_button(widgets::button(
            appearance,
            Some(Icon::ArrowUp),
            "Mostrar mensagens anteriores",
            ButtonVariant::Outline,
            view.mouse("older", ""),
            Action::ShowOlder,
        )));
    } else if content.shortened {
        column.add_child(divider(appearance, "O começo da conversa está no terminal"));
    }
    for (position, entry) in &content.entries[hidden..] {
        column.add_child(render_entry(view, *position, entry, appearance));
    }
    for text in &content.queued {
        column.add_child(bubble(appearance, text, 0, true));
    }
    if content.status() == SessionStatus::Working {
        let theme = appearance.theme();
        let color = theme.sub_text_color(theme.background());
        column.add_child(
            row()
                .with_child(sized_icon(Icon::Clock, color, 14.))
                .with_child(widgets::label(
                    appearance,
                    "Claude está trabalhando…",
                    13.,
                    color,
                ))
                .finish(),
        );
    }
    let content = Container::new(column.finish())
        .with_padding_top(24.)
        .with_padding_bottom(16.)
        .finish();
    widgets::scrollable(appearance, view.scroll.clone(), centered_column(content))
}

fn centered_button(button: Box<dyn Element>) -> Box<dyn Element> {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::Center)
        .with_child(button)
        .finish()
}

fn loading(appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Align::new(widgets::label(
        appearance,
        "Procurando a conversa…",
        TEXT_SIZE,
        theme.sub_text_color(theme.background()),
    ))
    .finish()
}

fn message(
    view: &ConversationView,
    appearance: &Appearance,
    title: &str,
    text: &str,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(10.)
        .with_child(widgets::strong(
            appearance,
            title,
            TEXT_SIZE,
            theme.main_text_color(theme.background()),
        ))
        .with_child(widgets::paragraph(
            appearance,
            text,
            13.,
            theme.sub_text_color(theme.background()),
        ))
        .with_child(widgets::button(
            appearance,
            Some(Icon::Terminal),
            "Abrir no Terminal",
            ButtonVariant::Primary,
            view.mouse("message", "terminal"),
            Action::ShowTerminal,
        ))
        .finish();
    Align::new(ConstrainedBox::new(column).with_max_width(420.).finish()).finish()
}

fn render_entry(
    view: &ConversationView,
    position: usize,
    entry: &Entry,
    appearance: &Appearance,
) -> Box<dyn Element> {
    match entry {
        Entry::User { text, images } => bubble(appearance, text, *images, false),
        Entry::Claude {
            text,
            formatted,
            id,
        } => {
            let theme = appearance.theme();
            let color = theme.main_text_color(theme.background());
            let words = match formatted {
                Some(formatted) => FormattedTextElement::new_arc(
                    formatted.clone(),
                    TEXT_SIZE,
                    appearance.ui_font_family(),
                    appearance.monospace_font_family(),
                    color.into(),
                    Default::default(),
                )
                .with_line_height_ratio(1.5)
                .register_default_click_handlers(|link: HyperlinkUrl, ctx, _| {
                    ctx.dispatch_typed_action(Action::OpenLink(link.url));
                })
                .finish(),
                None => widgets::paragraph(appearance, text.clone(), TEXT_SIZE, color),
            };
            let mut actions = Flex::row()
                .with_main_axis_size(MainAxisSize::Min)
                .with_spacing(2.)
                .with_child(widgets::icon_button(
                    appearance,
                    Icon::Copy,
                    view.mouse("copy", position.to_string()),
                    Action::Copy(text.clone()),
                    Some("Copiar resposta"),
                    false,
                ));
            if let Some(id) = id {
                actions.add_child(widgets::icon_button(
                    appearance,
                    Icon::GitBranch,
                    view.mouse("continue", position.to_string()),
                    Action::ContinueFrom(id.clone()),
                    Some("Continuar daqui em outra conversa (não desfaz arquivos)"),
                    false,
                ));
            }
            Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Start)
                .with_spacing(4.)
                .with_child(words)
                .with_child(actions.finish())
                .finish()
        }
        Entry::Steps(steps) => render_steps(view, position, steps, appearance),
        Entry::Interrupted => divider(appearance, "Você interrompeu o Claude"),
        Entry::Compacted => divider(appearance, "Conversa resumida para liberar espaço"),
        Entry::Failure { text } => {
            widgets::paragraph(appearance, text.clone(), 13., Fill::Solid(RED_TEXT))
        }
    }
}

fn bubble(appearance: &Appearance, text: &str, images: usize, queued: bool) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.main_text_color(theme.background());
    let sub = theme.sub_text_color(theme.background());
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::End)
        .with_spacing(4.);
    if images > 0 {
        let label = match images {
            1 => "1 imagem".to_owned(),
            _ => format!("{images} imagens"),
        };
        column.add_child(widgets::label(appearance, label, 12., sub));
    }
    if !text.is_empty() {
        let body = Container::new(
            Text::new(text.to_owned(), appearance.ui_font_family(), TEXT_SIZE)
                .with_color(color.into())
                .finish(),
        )
        .with_padding_left(14.)
        .with_padding_right(14.)
        .with_padding_top(9.)
        .with_padding_bottom(9.)
        .with_corner_radius(radius(12.));
        column.add_child(if queued {
            body.with_border(Border::all(1.).with_border_fill(neutral(theme, 20)))
                .finish()
        } else {
            body.with_background(neutral(theme, 15)).finish()
        });
    }
    if queued {
        column.add_child(widgets::label(appearance, "Na fila", 11., sub));
    }
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_main_axis_alignment(MainAxisAlignment::End)
        .with_child(
            Shrinkable::new(
                1.,
                ConstrainedBox::new(column.finish())
                    .with_max_width(540.)
                    .finish(),
            )
            .finish(),
        )
        .finish()
}

fn divider(appearance: &Appearance, text: &str) -> Box<dyn Element> {
    let theme = appearance.theme();
    centered_button(widgets::label(
        appearance,
        text,
        12.,
        theme.sub_text_color(theme.background()),
    ))
}

fn render_steps(
    view: &ConversationView,
    position: usize,
    steps: &[Step],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let open = view.open_steps.contains(&position);
    let text = summary(steps);
    let title = Hoverable::new(view.mouse("steps", position.to_string()), move |mouse| {
        let color = if mouse.is_mouse_over_element() {
            theme.main_text_color(theme.background())
        } else {
            theme.sub_text_color(theme.background())
        };
        let icon = if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_child(
                Shrinkable::new(1., widgets::label(appearance, text.clone(), 13., color)).finish(),
            )
            .with_child(sized_icon(icon, color, 12.))
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::ToggleSteps(position)))
    .finish();
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(title);
    if open {
        let mut list = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
        for step in steps {
            list.add_child(render_step(step, appearance));
        }
        column.add_child(
            Container::new(list.finish())
                .with_padding_top(4.)
                .with_padding_bottom(4.)
                .with_corner_radius(radius(8.))
                .with_background(fg_overlay(theme, 5))
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .finish(),
        );
    }
    column.finish()
}

fn render_step(step: &Step, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let sub = theme.sub_text_color(theme.background());
    let (icon, color) = match step.state {
        StepState::Running => (Icon::Clock, sub),
        StepState::Done => (Icon::Check, Fill::Solid(GREEN_TEXT)),
        StepState::Failed => (Icon::X, Fill::Solid(RED_TEXT)),
    };
    let verb = match step.kind {
        StepKind::Read => "Leu",
        StepKind::Search => "Buscou",
        StepKind::Edit => "Editou",
        StepKind::Run => "Rodou",
        StepKind::Web => "Web",
        StepKind::Agent => "Agente",
        StepKind::Question => "Perguntou",
        StepKind::Other => "Usou",
    };
    let mut line = row()
        .with_child(sized_icon(icon, color, 12.))
        .with_child(
            ConstrainedBox::new(widgets::label(appearance, verb, 12., sub))
                .with_width(64.)
                .finish(),
        )
        .with_child(
            Expanded::new(
                1.,
                widgets::mono(
                    appearance,
                    step.target.clone(),
                    12.,
                    theme.main_text_color(theme.background()),
                ),
            )
            .finish(),
        );
    if let Some((added, removed)) = step.change {
        line.add_child(widgets::label(
            appearance,
            format!("+{added}"),
            12.,
            Fill::Solid(GREEN_TEXT),
        ));
        line.add_child(widgets::label(
            appearance,
            format!("−{removed}"),
            12.,
            Fill::Solid(RED_TEXT),
        ));
    }
    Container::new(line.finish())
        .with_padding_left(12.)
        .with_padding_right(12.)
        .with_padding_top(5.)
        .with_padding_bottom(5.)
        .finish()
}

/// What Claude waits for: the last step still running, if any.
fn waiting(view: &ConversationView, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let pending = view
        .content
        .entries
        .iter()
        .rev()
        .find_map(|(_, entry)| match entry {
            Entry::Steps(steps) => steps.iter().find(|step| step.state == StepState::Running),
            Entry::User { .. }
            | Entry::Claude { .. }
            | Entry::Interrupted
            | Entry::Compacted
            | Entry::Failure { .. } => None,
        });
    let mut column = request_column(appearance, "Claude está esperando sua resposta");
    if let Some(step) = pending {
        column.add_child(widgets::mono(
            appearance,
            step.target.clone(),
            12.,
            theme.sub_text_color(theme.surface_1()),
        ));
    }
    column.add_child(answer_in_terminal(view, ButtonVariant::Primary, appearance));
    request_card(column, appearance)
}

fn request_column(appearance: &Appearance, title: &str) -> Flex {
    let theme = appearance.theme();
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(widgets::paragraph(
            appearance,
            title,
            13.,
            theme.main_text_color(theme.surface_1()),
        ))
}

fn answer_in_terminal(
    view: &ConversationView,
    variant: ButtonVariant,
    appearance: &Appearance,
) -> Box<dyn Element> {
    Flex::row()
        .with_child(widgets::button(
            appearance,
            Some(Icon::Terminal),
            "Responder no Terminal",
            variant,
            view.mouse("waiting", "terminal"),
            Action::ShowTerminal,
        ))
        .finish()
}

/// The dialog open in the terminal, with a row for each of its options.
fn request(view: &ConversationView, dialog: &Dialog, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let sub = theme.sub_text_color(theme.surface_1());
    let mut column = request_column(appearance, &dialog.question);
    if dialog.shortened {
        column.add_child(widgets::paragraph(
            appearance,
            "O pedido é maior que isto. Veja tudo no Terminal antes de responder.",
            12.,
            Fill::Solid(AMBER_TEXT),
        ));
    }
    if !dialog.context.is_empty() {
        // Wraps instead of cutting: this is what the person is about to approve.
        let context = Text::new(
            dialog.context.join("\n"),
            appearance.monospace_font_family(),
            12.,
        )
        .with_color(theme.main_text_color(theme.surface_1()).into())
        .finish();
        column.add_child(
            Container::new(context)
                .with_uniform_padding(8.)
                .with_corner_radius(radius(6.))
                .with_background(fg_overlay(theme, 5))
                .finish(),
        );
    }
    let by_digit = !dialog.multiple;
    if by_digit {
        for choice in &dialog.choices {
            let number = choice.number;
            let mut row = Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(2.)
                .with_child(widgets::paragraph(
                    appearance,
                    format!("{number}. {}", choice.label),
                    13.,
                    theme.main_text_color(theme.surface_1()),
                ));
            if !choice.description.is_empty() {
                row.add_child(widgets::paragraph(
                    appearance,
                    choice.description.clone(),
                    12.,
                    sub,
                ));
            }
            let row = row.finish();
            let hovered = view
                .mouse("answer", number.to_string())
                .lock()
                .unwrap()
                .is_mouse_over_element();
            let body = Container::new(row)
                .with_padding_left(10.)
                .with_padding_right(10.)
                .with_padding_top(6.)
                .with_padding_bottom(6.)
                .with_corner_radius(radius(6.))
                .with_background(fg_overlay(theme, if hovered { 15 } else { 5 }))
                .with_border(Border::all(1.).with_border_fill(theme.outline()))
                .finish();
            column.add_child(
                Hoverable::new(view.mouse("answer", number.to_string()), move |_| body)
                    .with_cursor(Cursor::PointingHand)
                    .on_click(move |ctx, _, _| {
                        ctx.dispatch_typed_action(Action::Answer(number));
                    })
                    .finish(),
            );
        }
    } else {
        column.add_child(widgets::paragraph(
            appearance,
            "Esta pergunta aceita várias respostas, que só dá para marcar no Terminal.",
            12.,
            sub,
        ));
    }
    let variant = if by_digit {
        ButtonVariant::Naked
    } else {
        ButtonVariant::Primary
    };
    column.add_child(answer_in_terminal(view, variant, appearance));
    request_card(column, appearance)
}

fn request_card(column: Flex, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Container::new(column.finish())
        .with_uniform_padding(12.)
        .with_margin_bottom(8.)
        .with_corner_radius(radius(12.))
        .with_background(theme.surface_1())
        .with_border(Border::all(1.).with_border_fill(Fill::Solid(AMBER_TEXT)))
        .finish()
}

fn message_box(view: &ConversationView, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let controls = SizeConstraintSwitch::new(
        controls(view, false, appearance),
        [(
            SizeConstraintCondition::WidthLessThan(COMPACT_WIDTH),
            controls(view, true, appearance),
        )],
    )
    .finish();
    let card = Container::new(
        Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(ChildView::new(&view.input).finish())
            .with_child(controls)
            .finish(),
    )
    .with_corner_radius(radius(12.))
    .with_background(theme.surface_1())
    .with_border(Border::all(1.).with_border_fill(fg_overlay(theme, 20)))
    .finish();
    Container::new(card).with_padding_bottom(16.).finish()
}

/// In a narrow pane, `compact` leaves only the icon of what has one.
fn controls(view: &ConversationView, compact: bool, appearance: &Appearance) -> Box<dyn Element> {
    let content = &view.content;
    let menu_button = |menu: Menu, key: &'static str, icon: Option<Icon>, label: &str| {
        let label = Some(label.to_owned()).filter(|_| !compact || icon.is_none());
        let button = text_button(view, appearance, key, icon, label, menu);
        if view.menu != Some(menu) {
            return button;
        }
        with_menu(button, menu, open_menu(view, menu, appearance))
    };
    let mode = view.permission_mode.map_or("Modo", mode_label);
    let limits = limits_label(content.limits.five_hour);
    let mut row = row()
        .with_spacing(2.)
        .with_child(square_button(
            view,
            appearance,
            "attach",
            Icon::Paperclip,
            "Anexar arquivos",
            ButtonVariant::Naked,
            Some(Action::ChooseFiles),
        ))
        .with_child(menu_button(
            Menu::Model,
            "model",
            None,
            content.model.as_deref().unwrap_or("Modelo"),
        ))
        .with_child(menu_button(
            Menu::Effort,
            "effort",
            None,
            content.effort.as_deref().map_or("Esforço", effort_label),
        ))
        .with_child(menu_button(Menu::Mode, "mode", Some(Icon::Shield), mode))
        .with_child(spacer())
        .with_child(menu_button(
            Menu::Limits,
            "limits",
            Some(Icon::Gauge),
            &limits,
        ));
    if content.status() == SessionStatus::Working {
        row.add_child(square_button(
            view,
            appearance,
            "stop",
            Icon::StopFilled,
            "Parar",
            ButtonVariant::Outline,
            Some(Action::Interrupt),
        ));
    }
    row.add_child(
        Container::new(square_button(
            view,
            appearance,
            "send",
            Icon::ArrowUp,
            "Enviar",
            ButtonVariant::Primary,
            view.has_text.then_some(Action::SendMessage),
        ))
        .with_margin_left(4.)
        .finish(),
    );
    Container::new(row.finish())
        .with_padding_top(6.)
        .with_padding_left(8.)
        .with_padding_right(8.)
        .with_padding_bottom(8.)
        .finish()
}

fn text_button(
    view: &ConversationView,
    appearance: &Appearance,
    key: &'static str,
    icon: Option<Icon>,
    label: Option<String>,
    menu: Menu,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.main_text_color(theme.surface_1());
    let open = view.menu == Some(menu);
    let has_arrow = match menu {
        Menu::Model | Menu::Effort | Menu::Mode => true,
        Menu::Limits => false,
    };
    Hoverable::new(view.mouse("controls", key), move |mouse| {
        let content = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(6.)
            .with_children(icon.map(|icon| sized_icon(icon, color, 14.)))
            .with_children(label.map(|label| widgets::label(appearance, label, 12., color)))
            .with_children(has_arrow.then(|| sized_icon(Icon::ChevronDown, color, 12.)))
            .finish();
        let mut button = Container::new(ConstrainedBox::new(content).with_height(28.).finish())
            .with_padding_left(8.)
            .with_padding_right(8.)
            .with_corner_radius(radius(4.));
        if let Some(background) =
            ghost_background(theme, mouse, open.then(|| fg_overlay(theme, 10)))
        {
            button = button.with_background(background);
        }
        button.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::ToggleMenu(menu)))
    .finish()
}

/// Without an `action` the button is off.
fn square_button(
    view: &ConversationView,
    appearance: &Appearance,
    key: &'static str,
    icon: Icon,
    hint: &str,
    variant: ButtonVariant,
    action: Option<Action>,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let state = view.mouse("controls", key);
    let hovered = state.lock().unwrap().is_mouse_over_element();
    let on = action.is_some();
    let mut button = Hoverable::new(state, move |mouse| {
        let ghost = ghost_background(theme, mouse, None);
        let (color, background, border) = match variant {
            ButtonVariant::Primary if on => (
                Fill::Solid(ON_ACCENT),
                Some(if mouse.is_mouse_over_element() {
                    theme.accent().with_opacity(80)
                } else {
                    theme.accent()
                }),
                None,
            ),
            ButtonVariant::Primary => (
                theme.sub_text_color(theme.surface_1()),
                Some(theme.accent().with_opacity(25)),
                None,
            ),
            ButtonVariant::Outline => (
                theme.main_text_color(theme.surface_1()),
                ghost,
                Some(fg_overlay(theme, 20)),
            ),
            ButtonVariant::Naked => (theme.main_text_color(theme.surface_1()), ghost, None),
            ButtonVariant::Danger => (Fill::Solid(RED_TEXT), ghost, None),
        };
        let glyph = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_main_axis_alignment(MainAxisAlignment::Center)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_child(sized_icon(icon, color, 14.))
            .finish();
        let mut button = Container::new(
            ConstrainedBox::new(glyph)
                .with_width(BUTTON_SIZE)
                .with_height(BUTTON_SIZE)
                .finish(),
        )
        .with_corner_radius(radius(8.));
        if let Some(background) = background {
            button = button.with_background(background);
        }
        if let Some(border) = border {
            button = button.with_border(Border::all(1.).with_border_fill(border));
        }
        button.finish()
    });
    if let Some(action) = action {
        button = button
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()));
    }
    let button = button.finish();
    if hovered && on {
        with_tooltip(button, tooltip(appearance, hint), TooltipSide::AboveRight)
    } else {
        button
    }
}

fn with_menu(button: Box<dyn Element>, menu: Menu, card: Box<dyn Element>) -> Box<dyn Element> {
    let (parent, child) = match menu {
        Menu::Model | Menu::Effort | Menu::Mode => (ParentAnchor::TopLeft, ChildAnchor::BottomLeft),
        Menu::Limits => (ParentAnchor::TopRight, ChildAnchor::BottomRight),
    };
    let card = Dismiss::new(card)
        .on_dismiss(|ctx, _| ctx.dispatch_typed_action(Action::CloseMenu))
        .prevent_interaction_with_other_elements()
        .finish();
    let mut stack = Stack::new().with_child(button);
    stack.add_positioned_overlay_child(
        card,
        OffsetPositioning::offset_from_parent(
            vec2f(0., -8.),
            ParentOffsetBounds::WindowByPosition,
            parent,
            child,
        ),
    );
    stack.finish()
}

fn open_menu(view: &ConversationView, menu: Menu, appearance: &Appearance) -> Box<dyn Element> {
    let content = &view.content;
    match menu {
        Menu::Model => {
            let options = MODELS.map(|(name, command)| MenuOption {
                name,
                help: None,
                selected: content
                    .model
                    .as_deref()
                    .is_some_and(|model| model.starts_with(name)),
                action: Action::Send(command.to_owned()),
            });
            options_menu(view, "Modelo", 248., options, appearance)
        }
        Menu::Effort => {
            let options = EFFORTS.map(|(name, level)| MenuOption {
                name,
                help: None,
                selected: content.effort.as_deref() == Some(level),
                action: Action::Send(format!("/effort {level}")),
            });
            options_menu(view, "Esforço", 200., options, appearance)
        }
        Menu::Mode => {
            let options = offered_modes(&view.seen_modes)
                .into_iter()
                .map(|mode| MenuOption {
                    name: mode_label(mode),
                    help: Some(mode_help(mode)),
                    selected: view.permission_mode == Some(mode),
                    action: Action::SetMode(mode),
                });
            options_menu(view, "Permissões", 280., options, appearance)
        }
        Menu::Limits => limits_card(view, appearance),
    }
}

struct MenuOption {
    name: &'static str,
    help: Option<&'static str>,
    selected: bool,
    action: Action,
}

fn options_menu(
    view: &ConversationView,
    title: &str,
    width: f32,
    options: impl IntoIterator<Item = MenuOption>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let main = theme.main_text_color(theme.surface_2());
    let sub = theme.sub_text_color(theme.surface_2());
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(
            Container::new(widgets::label(appearance, title.to_uppercase(), 10., sub))
                .with_padding_left(14.)
                .with_padding_right(14.)
                .with_padding_top(5.)
                .with_padding_bottom(5.)
                .finish(),
        );
    for option in options {
        let words = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(2.)
            .with_child(widgets::label(appearance, option.name, 12., main))
            .with_children(
                option
                    .help
                    .map(|help| widgets::label(appearance, help, 11., sub)),
            )
            .finish();
        let content = row()
            .with_child(Expanded::new(1., words).finish())
            .with_children(option.selected.then(|| sized_icon(Icon::Check, main, 14.)))
            .finish();
        let action = option.action;
        column.add_child(
            Hoverable::new(view.mouse("option", option.name), move |mouse| {
                let mut body = Container::new(content)
                    .with_padding_left(14.)
                    .with_padding_right(14.)
                    .with_padding_top(7.)
                    .with_padding_bottom(7.);
                if let Some(background) = ghost_background(theme, mouse, None) {
                    body = body.with_background(background);
                }
                body.finish()
            })
            .with_cursor(Cursor::PointingHand)
            .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
            .finish(),
        );
    }
    ConstrainedBox::new(
        Container::new(column.finish())
            .with_padding_top(9.)
            .with_padding_bottom(9.)
            .with_corner_radius(radius(5.))
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_width(width)
    .finish()
}

/// The modes that every session has, and the others only where Claude was seen in them.
pub(super) fn offered_modes(seen: &[PermissionMode]) -> Vec<PermissionMode> {
    [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Plan,
        PermissionMode::Auto,
        PermissionMode::DontAsk,
        PermissionMode::Bypass,
    ]
    .into_iter()
    .filter(|mode| match mode {
        PermissionMode::Ask | PermissionMode::AcceptEdits | PermissionMode::Plan => true,
        PermissionMode::Auto | PermissionMode::DontAsk | PermissionMode::Bypass => {
            seen.contains(mode)
        }
    })
    .collect()
}

fn mode_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "Pede aprovação",
        PermissionMode::AcceptEdits => "Aceita edições",
        PermissionMode::Plan => "Só planeja",
        PermissionMode::Auto => "Automático",
        PermissionMode::DontAsk => "Nega sem perguntar",
        PermissionMode::Bypass => "Libera tudo",
    }
}

fn mode_help(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "Pergunta antes de editar ou rodar",
        PermissionMode::AcceptEdits => "Edita sozinho, pergunta para rodar",
        PermissionMode::Plan => "Lê e propõe, sem mudar nada",
        PermissionMode::Auto => "Decide sozinho quando perguntar",
        PermissionMode::DontAsk => "Só faz o que já está permitido",
        PermissionMode::Bypass => "Edita e roda sem perguntar",
    }
}

/// The level itself when Claude Code reports one that this list does not have.
pub(super) fn effort_label(level: &str) -> &str {
    EFFORTS
        .iter()
        .find(|(_, known)| *known == level)
        .map_or(level, |(name, _)| *name)
}

/// `projeto · branch`, with what is known of it.
pub(super) fn place(folder: Option<&Path>, branch: Option<&str>) -> String {
    let project = folder
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned());
    [project, branch.map(str::to_owned)]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

pub(super) fn limits_label(window: Option<Window>) -> String {
    match window {
        Some(window) => format!("5h · {:.0}%", window.used_percentage),
        None => "Limites".to_owned(),
    }
}

pub(super) fn limit_warning(window: Option<Window>) -> Option<String> {
    let window = window.filter(|window| window.used_percentage >= WARNING_PERCENTAGE)?;
    let used = format!(
        "Você usou {:.0}% do limite de 5 horas.",
        window.used_percentage
    );
    Some(match resets(window) {
        Some(resets) => format!("{used} {resets}."),
        None => used,
    })
}

fn resets(window: Window) -> Option<String> {
    let time = DateTime::from_timestamp(window.resets_at?, 0)?.with_timezone(&Local);
    Some(if time.date_naive() == Local::now().date_naive() {
        format!("Renova hoje às {}", time.format("%H:%M"))
    } else {
        format!("Renova em {}", time.format("%d/%m às %H:%M"))
    })
}

fn limits_card(view: &ConversationView, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let content = &view.content;
    let sub = theme.sub_text_color(theme.surface_2());
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(12.);
    let windows = [
        ("Limite de 5 horas", content.limits.five_hour),
        ("Limite da semana", content.limits.seven_day),
    ];
    for (name, window) in windows {
        if let Some(window) = window {
            column.add_child(meter(
                appearance,
                name,
                window.used_percentage,
                resets(window),
            ));
        }
    }
    let tokens = content
        .context_tokens
        .map(|tokens| format!("{} mil tokens na conversa", tokens.div_ceil(1000)));
    match (content.limits.context_percentage, tokens) {
        (Some(used), tokens) => {
            column.add_child(meter(appearance, "Contexto da conversa", used, tokens));
        }
        (None, Some(tokens)) => {
            column.add_child(widgets::label(appearance, tokens, 12., sub));
        }
        (None, None) => {}
    }
    let (text, label, on) = if !content.limits_enabled {
        (
            Some(
                "O Claude Code informa os limites pela linha de status dele. Ativar muda essa \
                 linha nas configurações do Claude Code e não gasta tokens.",
            ),
            "Ativar limites",
            true,
        )
    } else if content.limits.five_hour.is_none() {
        (
            Some("Os limites chegam depois da próxima resposta, em planos com assinatura."),
            "Desativar",
            false,
        )
    } else {
        (None, "Desativar", false)
    };
    if let Some(text) = text {
        column.add_child(widgets::paragraph(appearance, text, 12., sub));
    }
    let variant = if on {
        ButtonVariant::Primary
    } else {
        ButtonVariant::Naked
    };
    column.add_child(
        Flex::row()
            .with_child(widgets::button(
                appearance,
                None,
                label,
                variant,
                view.mouse("limits", "toggle"),
                Action::SetLimits(on),
            ))
            .finish(),
    );
    ConstrainedBox::new(
        Container::new(column.finish())
            .with_uniform_padding(14.)
            .with_corner_radius(radius(6.))
            .with_background(theme.surface_2())
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_width(300.)
    .finish()
}

fn meter(
    appearance: &Appearance,
    name: &str,
    used: f64,
    detail: Option<String>,
) -> Box<dyn Element> {
    const WIDTH: f32 = 270.;
    let theme = appearance.theme();
    let main = theme.main_text_color(theme.surface_2());
    let filled = WIDTH * (used.clamp(0., 100.) / 100.) as f32;
    let color = if used >= WARNING_PERCENTAGE {
        Fill::Solid(AMBER_TEXT)
    } else {
        theme.accent()
    };
    let bar = |width: f32, color: Fill| {
        ConstrainedBox::new(
            Container::new(Flex::row().finish())
                .with_background(color)
                .with_corner_radius(radius(2.))
                .finish(),
        )
        .with_width(width)
        .with_height(4.)
        .finish()
    };
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(6.)
        .with_child(
            row()
                .with_child(widgets::strong(appearance, name, 12., main))
                .with_child(spacer())
                .with_child(widgets::label(appearance, format!("{used:.0}%"), 12., main))
                .finish(),
        )
        .with_child(
            Stack::new()
                .with_child(bar(WIDTH, neutral(theme, 25)))
                .with_child(bar(filled, color))
                .finish(),
        );
    if let Some(detail) = detail {
        column.add_child(widgets::label(
            appearance,
            detail,
            11.,
            theme.sub_text_color(theme.surface_2()),
        ));
    }
    column.finish()
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
