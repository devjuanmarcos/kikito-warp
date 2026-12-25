use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::{Fill, WarpTheme};
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex,
    MainAxisSize, ParentElement, Text, Wrap,
};

use super::super::panel_widgets::{self as widgets, AMBER_TEXT, ButtonVariant, RED_TEXT};
use super::super::ws_style::{radius, sized_icon};
use super::logs::{Author, EnvironmentLogs, LogsAction, SHOWN_LINES, ShownLine};
use super::render::{column, padded, row, spacer};
use crate::appearance::Appearance;
use crate::containers::is_error_line;

const HEADER_HEIGHT: f32 = 40.;
const TIME_WIDTH: f32 = 58.;
const NAME_WIDTH: f32 = 96.;
const LINE_SIZE: f32 = 11.;

/// Red is left out: it marks errors.
fn service_color(index: usize, theme: &WarpTheme) -> ColorU {
    let normal = &theme.terminal_colors().normal;
    let bright = &theme.terminal_colors().bright;
    let colors = [
        normal.cyan,
        normal.magenta,
        normal.green,
        normal.yellow,
        normal.blue,
        bright.cyan,
        bright.magenta,
        bright.green,
    ];
    colors[index % colors.len()].into()
}

pub(super) fn render(
    logs: &EnvironmentLogs,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let page = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(logs, appearance))
        .with_child(padded(toolbar(logs, appearance, app), 14., 10., 10.))
        .with_child(Expanded::new(1., padded(lines(logs, appearance), 14., 0., 14.)).finish())
        .finish();
    Container::new(page)
        .with_background(theme.surface_1())
        .finish()
}

fn header(logs: &EnvironmentLogs, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let line = row(8.)
        .with_child(sized_icon(
            Icon::Terminal,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Logs juntos",
            12.,
            theme.main_text_color(background),
        ))
        .with_child(spacer())
        .with_child(widgets::button(
            appearance,
            Some(Icon::Copy),
            if logs.copied { "Copiado" } else { "Copiar" },
            ButtonVariant::Naked,
            logs.mouse("header", "copy"),
            LogsAction::Copy,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Enviar para o chat",
            ButtonVariant::Outline,
            logs.mouse("header", "chat"),
            LogsAction::SendToChat,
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

fn toolbar(logs: &EnvironmentLogs, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut services = vec![widgets::toggle_pill(
        appearance,
        "Todos",
        logs.shows_all(),
        logs.mouse("service", ""),
        LogsAction::ShowAll,
    )];
    for (index, name) in logs.services.iter().enumerate() {
        let choice = Flex::row()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(5.)
            .with_child(widgets::dot(service_color(index, theme), 8.))
            .with_child(widgets::toggle_pill(
                appearance,
                name,
                logs.is_chosen(name),
                logs.mouse("service", name),
                LogsAction::ToggleService(name.clone()),
            ))
            .finish();
        services.push(choice);
    }
    let services = Wrap::row()
        .with_spacing(10.)
        .with_run_spacing(6.)
        .with_children(services)
        .finish();
    let input = ConstrainedBox::new(widgets::text_input(
        appearance,
        &logs.filter_input,
        logs.filter_input.is_focused(app),
    ))
    .with_height(26.)
    .finish();
    let filters = row(8.)
        .with_child(Expanded::new(1., input).finish())
        .with_child(widgets::toggle_pill(
            appearance,
            "Seguir",
            logs.follow,
            logs.mouse("filter", "follow"),
            LogsAction::ToggleFollow,
        ))
        .with_child(widgets::toggle_pill(
            appearance,
            "Só erros",
            logs.errors_only,
            logs.mouse("filter", "errors"),
            LogsAction::ToggleErrorsOnly,
        ))
        .finish();
    column(10.)
        .with_child(services)
        .with_child(filters)
        .finish()
}

fn lines(logs: &EnvironmentLogs, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.background();
    let visible = logs.visible_lines();
    let content = if visible.is_empty() {
        Align::new(widgets::label(
            appearance,
            if logs.has_lines() {
                "Nenhuma linha passa pelo filtro."
            } else {
                "Nenhuma linha ainda."
            },
            12.,
            theme.sub_text_color(background),
        ))
        .finish()
    } else {
        let mut list = column(1.);
        let hidden = visible.len().saturating_sub(SHOWN_LINES);
        if hidden > 0 {
            list.add_child(widgets::label(
                appearance,
                format!("{hidden} linhas mais antigas: filtre para ver, ou use Copiar."),
                LINE_SIZE,
                theme.hint_text_color(background),
            ));
        }
        for line in &visible[hidden..] {
            list.add_child(log_row(logs, line, appearance));
        }
        widgets::scrollable(
            appearance,
            logs.scroll.clone(),
            padded(list.finish(), 10., 8., 8.),
        )
    };
    Container::new(content)
        .with_background(background)
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish()
}

fn log_row(logs: &EnvironmentLogs, line: &ShownLine, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.background();
    let color = match line.author {
        Author::Kikito => Fill::Solid(AMBER_TEXT),
        Author::Service if is_error_line(&line.text) => Fill::Solid(RED_TEXT),
        Author::Service => theme.main_text_color(background),
    };
    let text = Text::new(
        line.text.clone(),
        appearance.monospace_font_family(),
        LINE_SIZE,
    )
    .with_color(color.into())
    .finish();
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(8.)
        .with_child(
            ConstrainedBox::new(widgets::mono(
                appearance,
                line.time.clone(),
                LINE_SIZE,
                theme.hint_text_color(background),
            ))
            .with_width(TIME_WIDTH)
            .finish(),
        )
        .with_child(
            ConstrainedBox::new(widgets::mono(
                appearance,
                logs.services[line.service].clone(),
                LINE_SIZE,
                Fill::Solid(service_color(line.service, theme)),
            ))
            .with_width(NAME_WIDTH)
            .finish(),
        )
        .with_child(Expanded::new(1., text).finish())
        .finish()
}
