use chrono::Local;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, Resizable,
};

use super::super::claude_accounts::account_bar;
use super::super::panel_widgets::{self as widgets, AMBER_TEXT, RED_TEXT};
use super::super::project_folders::project_folders;
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::summary::{Filter, Line, Period, Summary, amount, cost_label, dollars, summarize};
use super::{UsageAction, UsagePanel};
use crate::appearance::Appearance;
use crate::containers::Scope;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 340.;
const CHART_HEIGHT: f32 = 72.;
const MAXIMUM_CONVERSATIONS: usize = 20;
const EXPLANATION: &str = "Estimativa pelos preços da API da Anthropic, a partir do que o Claude Code \
grava neste computador. Em plano por assinatura isto não é uma cobrança. O valor pode ser diferente \
do que o próprio Claude Code mostra.";

pub(super) fn render(
    panel: &UsagePanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance))
        .with_child(scope_bar(panel, appearance));
    let accounts = account_bar(
        appearance,
        &panel.accounts,
        panel.account.as_deref(),
        |account| panel.mouse("account", account),
        UsageAction::SetAccount,
    );
    if let Some(accounts) = accounts {
        content.add_child(padded(accounts, 14., 10., 0.));
    }
    content.add_child(period_bar(panel, appearance));
    content.add_child(Expanded::new(1., body(panel, appearance, app)).finish());
    Resizable::new(
        panel.width.clone(),
        Container::new(content.finish())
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

fn body(panel: &UsagePanel, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let centered = |text: &str, color: Fill| {
        Align::new(padded(
            widgets::paragraph(appearance, text, 12., color),
            20.,
            0.,
            0.,
        ))
        .finish()
    };
    if !panel.loaded {
        return centered(
            "Lendo as conversas do Claude… A primeira vez demora mais.",
            muted,
        );
    }
    if let Some(error) = panel.error.as_deref().filter(|_| panel.rows.is_empty()) {
        return centered(error, Fill::Solid(RED_TEXT));
    }
    let summary = summarize(
        &panel.rows,
        &project_folders(panel.workspace_model.as_ref(app)),
        &panel.accounts,
        Filter {
            account: panel.account.as_deref(),
            project: panel.selected_project(app),
            scope: panel.scope,
            period: panel.period,
        },
        Local::now().date_naive(),
    );
    if summary.total.requests == 0 {
        let text = match (panel.scope, panel.account.is_some()) {
            (Scope::Project, true) => "Nenhum uso desta conta neste projeto no período.",
            (Scope::Project, false) => "Nenhum uso do Claude neste projeto no período.",
            (Scope::All, true) => "Nenhum uso desta conta no período.",
            (Scope::All, false) => "Nenhum uso do Claude no período.",
        };
        return centered(text, muted);
    }

    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    if let Some(error) = &panel.error {
        column.add_child(message(appearance, error, Fill::Solid(RED_TEXT)));
    }
    column.add_child(totals(&summary, appearance));
    if summary.days.len() > 1 {
        column.add_child(chart(panel, &summary, appearance));
    }
    if summary.total.unpriced > 0 {
        let text = format!(
            "{} pedidos usaram um modelo sem preço conhecido e ficaram fora do valor.",
            summary.total.unpriced
        );
        column.add_child(message(appearance, &text, Fill::Solid(AMBER_TEXT)));
    }
    if !summary.accounts.is_empty() {
        column.add_child(section("Contas", &summary.accounts, &summary, appearance));
    }
    if !summary.projects.is_empty() {
        column.add_child(section("Projetos", &summary.projects, &summary, appearance));
    }
    column.add_child(section("Modelos", &summary.models, &summary, appearance));
    let shown = summary.conversations.len().min(MAXIMUM_CONVERSATIONS);
    let title = if shown < summary.conversations.len() {
        format!("Conversas · {shown} de {}", summary.conversations.len())
    } else {
        "Conversas".to_owned()
    };
    column.add_child(section(
        &title,
        &summary.conversations[..shown],
        &summary,
        appearance,
    ));
    column.add_child(message(appearance, EXPLANATION, muted));
    widgets::scrollable(appearance, panel.scroll.clone(), column.finish())
}

fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

fn padded(content: Box<dyn Element>, horizontal: f32, top: f32, bottom: f32) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(horizontal)
        .with_padding_right(horizontal)
        .with_padding_top(top)
        .with_padding_bottom(bottom)
        .finish()
}

fn message(appearance: &Appearance, text: &str, color: Fill) -> Box<dyn Element> {
    padded(
        widgets::paragraph(appearance, text, 11., color),
        14.,
        8.,
        8.,
    )
}

fn header(panel: &UsagePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::PieChart,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Uso do Claude",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(spacer())
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            UsageAction::Close,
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

fn scope_bar(panel: &UsagePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.);
    for (label, scope) in [("Este projeto", Scope::Project), ("Todos", Scope::All)] {
        segments.add_child(widgets::segment(
            appearance,
            label,
            panel.scope == scope,
            panel.mouse("scope", label),
            UsageAction::SetScope(scope),
        ));
    }
    let segments = Container::new(segments.finish())
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(segments)
        .with_child(spacer())
        .finish();
    padded(row, 14., 10., 0.)
}

fn period_bar(panel: &UsagePanel, appearance: &Appearance) -> Box<dyn Element> {
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_spacing(6.);
    for period in Period::ALL {
        row.add_child(widgets::toggle_pill(
            appearance,
            period.label(),
            panel.period == period,
            panel.mouse("period", period.label()),
            UsageAction::SetPeriod(period),
        ));
    }
    padded(row.finish(), 14., 10., 6.)
}

fn totals(summary: &Summary, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let tokens = &summary.total.tokens;
    let detail = format!(
        "{} tokens · {} de saída · {} lidos do cache",
        amount(tokens.all()),
        amount(tokens.output),
        amount(tokens.cache_read),
    );
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(2.)
        .with_child(widgets::strong(
            appearance,
            cost_label(&summary.total),
            22.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            detail,
            11.,
            theme.sub_text_color(background),
        ))
        .finish();
    padded(column, 14., 8., 6.)
}

fn chart(panel: &UsagePanel, summary: &Summary, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let hint = theme.hint_text_color(theme.surface_1());
    let highest = summary
        .days
        .iter()
        .map(|(_, total)| total.cost)
        .fold(0., f64::max);
    let mut bars = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::End)
        .with_spacing(if summary.days.len() > 31 { 1. } else { 3. });
    let mut pointed = None;
    for (day, total) in &summary.days {
        let share = if highest > 0. {
            (total.cost / highest) as f32
        } else {
            0.
        };
        let state = panel.mouse("day", &day.to_string());
        if state.lock().unwrap().is_mouse_over_element() {
            pointed = Some((day, total));
        }
        let accent = theme.accent();
        let soft = fg_overlay(theme, 10);
        let used = total.requests > 0;
        // The whole column answers to the mouse, however short its bar is.
        let bar = Hoverable::new(state, move |mouse| {
            let height = if used {
                (share * CHART_HEIGHT).max(2.)
            } else {
                1.
            };
            let bar = ConstrainedBox::new(
                Container::new(Flex::row().with_main_axis_size(MainAxisSize::Max).finish())
                    .with_background(if used { accent } else { soft })
                    .with_corner_radius(radius(1.))
                    .finish(),
            )
            .with_height(height)
            .finish();
            let column = Flex::column()
                .with_main_axis_size(MainAxisSize::Max)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_child(spacer())
                .with_child(bar)
                .finish();
            let mut column = Container::new(
                ConstrainedBox::new(column)
                    .with_height(CHART_HEIGHT)
                    .finish(),
            );
            if mouse.is_mouse_over_element() {
                column = column.with_background(soft);
            }
            column.finish()
        })
        .finish();
        bars.add_child(Expanded::new(1., bar).finish());
    }
    let (first, last) = match (summary.days.first(), summary.days.last()) {
        (Some((first, _)), Some((last, _))) => (first, last),
        (None, _) | (_, None) => return Flex::row().finish(),
    };
    let caption = match pointed {
        Some((day, total)) => format!(
            "{} · {} · {} tokens",
            day.format("%d/%m"),
            cost_label(total),
            amount(total.tokens.all())
        ),
        None => format!("maior dia: {}", dollars(highest)),
    };
    let legend = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(widgets::label(
            appearance,
            first.format("%d/%m").to_string(),
            10.,
            hint,
        ))
        .with_child(spacer())
        .with_child(widgets::label(appearance, caption, 10., hint))
        .with_child(spacer())
        .with_child(widgets::label(
            appearance,
            last.format("%d/%m").to_string(),
            10.,
            hint,
        ))
        .finish();
    let column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(4.)
        .with_child(bars.finish())
        .with_child(legend)
        .finish();
    padded(column, 14., 6., 8.)
}

fn section(
    title: &str,
    lines: &[Line],
    summary: &Summary,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
        .with_child(widgets::overline(appearance, title));
    for line in lines {
        column.add_child(line_row(line, summary.total.cost, appearance));
    }
    padded(column.finish(), 14., 12., 4.)
}

fn line_row(line: &Line, whole: f64, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut names = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(1.)
        .with_child(widgets::label(
            appearance,
            line.name.clone(),
            12.,
            theme.main_text_color(background),
        ));
    if let Some(detail) = &line.detail {
        names.add_child(widgets::label(
            appearance,
            detail.clone(),
            10.,
            theme.hint_text_color(background),
        ));
    }
    let percentage = if whole > 0. {
        format!(" · {:.0}%", line.total.cost / whole * 100.)
    } else {
        String::new()
    };
    let numbers = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::End)
        .with_spacing(1.)
        .with_child(widgets::label(
            appearance,
            cost_label(&line.total),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            format!("{} tokens{percentage}", amount(line.total.tokens.all())),
            10.,
            theme.hint_text_color(background),
        ))
        .finish();
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(10.)
        .with_child(Expanded::new(1., names.finish()).finish())
        .with_child(numbers)
        .finish()
}
