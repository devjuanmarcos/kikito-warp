//! One pull request from the inside.

use chrono::Utc;
use kikito_pull_requests::{
    Answer, CheckOutcome, Conclusion, Lifecycle, PullRequest, ReviewDecision, ago,
};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::elements::{
    Border, Container, Element, Expanded, Flex, FormattedTextElement, Hoverable, HyperlinkUrl,
    ParentElement, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;

use super::super::environments::{GRAY_DOT, RED_DOT};
use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius};
use super::reader::{Conversation, Page, Remark, Words};
use super::render::{
    account_question, centered, close_button, column, failure_page, footer, header_bar, problem,
    refresh_button, row, segment_bar, spacer,
};
use super::{OpenPullRequest, PullRequestsAction as Action, PullRequestsPanel, Tab};
use crate::appearance::Appearance;

const TEXT_SIZE: f32 = 12.;

pub(super) fn header(
    panel: &PullRequestsPanel,
    open: &OpenPullRequest,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let reference = &open.reference;
    let linked = panel.linked(reference);
    let name = widgets::mono(
        appearance,
        format!("{} #{}", reference.repository.name, reference.number),
        11.,
        muted,
    );
    let row = row(4.)
        .with_child(widgets::icon_button(
            appearance,
            Icon::ArrowLeft,
            panel.mouse("header", "back"),
            Action::Back,
            Some("Voltar para a lista"),
            false,
        ))
        .with_child(Expanded::new(1., name).finish())
        .with_child(refresh_button(panel, appearance))
        .with_child(widgets::icon_button(
            appearance,
            Icon::Link,
            panel.mouse("header", "link"),
            Action::ToggleLink(reference.clone()),
            Some(if linked {
                "Desvincular do projeto"
            } else {
                "Vincular ao projeto"
            }),
            linked,
        ))
        .with_child(widgets::icon_button(
            appearance,
            Icon::LinkExternal,
            panel.mouse("header", "external"),
            Action::OpenLink(reference.url()),
            Some("Abrir no GitHub"),
            false,
        ))
        .with_child(close_button(panel, appearance));
    header_bar(row, 8., appearance)
}

pub(super) fn add_page(
    panel: &PullRequestsPanel,
    open: &OpenPullRequest,
    content: &mut Flex,
    appearance: &Appearance,
) {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let (page, failure) = match &open.page {
        None => {
            let waiting = centered("Lendo o pull request…", muted, appearance);
            content.add_child(Expanded::new(1., waiting).finish());
            return;
        }
        Some(Err(failure)) => {
            let failure = failure_page(panel, failure, appearance);
            content.add_child(Expanded::new(1., failure).finish());
            return;
        }
        Some(Ok(Answer::ChooseAccount)) => {
            let logins = logins(panel, open);
            let question = account_question(panel, &open.reference.repository, &logins, appearance);
            content.add_child(Container::new(question).with_uniform_padding(14.).finish());
            return;
        }
        Some(Ok(Answer::Failed { message, .. })) => {
            let failure = centered(message, Fill::Solid(RED_TEXT), appearance);
            content.add_child(Expanded::new(1., failure).finish());
            return;
        }
        Some(Ok(Answer::Ready { value, problem, .. })) => (value, problem),
    };

    let mut body = column(12.).with_child(title(&page.summary, appearance));
    if let Some(failure) = failure {
        body.add_child(problem(
            &format!("Não consegui atualizar. {failure}"),
            appearance,
        ));
    }
    if page.summary.lifecycle == Lifecycle::Open {
        body.add_child(missing(&page.summary, appearance));
    }
    body.add_child(tabs(panel, open, page, appearance));
    match open.tab {
        Tab::Summary if page.body.text.is_empty() => {
            body.add_child(nothing("Sem descrição.", appearance))
        }
        Tab::Summary => body.add_child(words(&page.body, appearance)),
        Tab::Comments => add_comments(panel, open, page, &mut body, appearance),
        Tab::Checks => add_checks(panel, page, &mut body, appearance),
        Tab::Files => add_files(page, &mut body, appearance),
    }
    let body = Container::new(body.finish())
        .with_uniform_padding(14.)
        .finish();
    let body = widgets::scrollable(appearance, panel.detail_scroll.clone(), body);
    content.add_child(Expanded::new(1., body).finish());

    if page.summary.lifecycle == Lifecycle::Open {
        let hint = widgets::label(
            appearance,
            "Vai para o agente aberto, ou abre o Claude.",
            11.,
            muted,
        );
        let ask = row(8.)
            .with_child(widgets::button(
                appearance,
                Some(Icon::Terminal),
                "Pedir ao agente para resolver",
                ButtonVariant::Primary,
                panel.mouse("detail", "agent"),
                Action::AskAgent(open.reference.clone()),
            ))
            .with_child(Expanded::new(1., hint).finish())
            .finish();
        content.add_child(footer(ask, appearance));
    }
}

fn logins(panel: &PullRequestsPanel, open: &OpenPullRequest) -> Vec<String> {
    let Some(Ok(overview)) = &panel.overview else {
        return Vec::new();
    };
    let host = &open.reference.repository.host;
    overview
        .repositories
        .iter()
        .map(|entry| (&entry.repository.host, &entry.logins))
        .chain(
            overview
                .linked
                .iter()
                .map(|entry| (&entry.reference.repository.host, &entry.logins)),
        )
        .find(|(known, _)| *known == host)
        .map(|(_, logins)| logins.clone())
        .unwrap_or_default()
}

fn title(summary: &PullRequest, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let title = Text::new(summary.title.clone(), appearance.ui_font_family(), 15.)
        .with_style(Properties::default().weight(Weight::Semibold))
        .with_color(theme.main_text_color(background).into())
        .finish();
    let (state, tone) = match (summary.lifecycle, summary.draft) {
        (Lifecycle::Merged, _) => ("Juntado", Tone::Neutral),
        (Lifecycle::Closed, _) => ("Fechado", Tone::Danger),
        (Lifecycle::Open, true) => ("Rascunho", Tone::Neutral),
        (Lifecycle::Open, false) => ("Aberto", Tone::Ok),
    };
    let branches = widgets::mono(
        appearance,
        format!("{} → {}", summary.head, summary.base),
        11.,
        muted,
    );
    let facts = format!(
        "{} · {} · {} commits · {} arquivos",
        summary.author,
        ago(summary.created_at, Utc::now()),
        summary.commits,
        summary.files,
    );
    column(6.)
        .with_child(title)
        .with_child(
            row(8.)
                .with_child(widgets::tag(appearance, state, tone, false))
                .with_child(Expanded::new(1., branches).finish())
                .finish(),
        )
        .with_child(
            row(6.)
                .with_child(widgets::label(appearance, facts, 11., muted))
                .with_children(changes(summary.additions, summary.deletions, appearance))
                .finish(),
        )
        .finish()
}

fn changes(additions: u64, deletions: u64, appearance: &Appearance) -> [Box<dyn Element>; 2] {
    [
        (format!("+{additions}"), GREEN_TEXT),
        (format!("−{deletions}"), RED_TEXT),
    ]
    .map(|(text, color)| widgets::label(appearance, text, 11., Fill::Solid(color)))
}

/// What stands between an open pull request and its merge, line by line.
fn missing(summary: &PullRequest, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let good = |text: &str| (GREEN_DOT, Fill::Solid(GREEN_TEXT), text.to_owned());
    let waiting = |text: String| (AMBER_DOT, Fill::Solid(AMBER_TEXT), text);
    let bad = |text: String| (RED_DOT, Fill::Solid(RED_TEXT), text);

    let checks = summary.checks;
    let checks = if checks.total() == 0 {
        (GRAY_DOT, muted, "nenhum neste commit".to_owned())
    } else if checks.failed > 0 {
        let failed = plural(checks.failed, "falhou", "falharam");
        let mut text = format!("{failed} · {}", plural(checks.passed, "passou", "passaram"));
        if checks.running > 0 {
            text.push_str(&format!(" · {} rodando", checks.running));
        }
        bad(text)
    } else if checks.running > 0 {
        waiting(format!(
            "{} rodando · {}",
            checks.running,
            plural(checks.passed, "passou", "passaram")
        ))
    } else {
        good(&plural(checks.passed, "passou", "passaram"))
    };
    let comments = match summary.open_threads {
        0 => good("nenhum sem resolver"),
        count => waiting(format!("{count} sem resolver")),
    };
    let review = match summary.review {
        ReviewDecision::Approved => good("aprovado"),
        ReviewDecision::ChangesRequested => bad("mudanças pedidas".to_owned()),
        ReviewDecision::Required => waiting("aguardando revisão".to_owned()),
        ReviewDecision::NotNeeded => (GRAY_DOT, muted, "não exigidas".to_owned()),
    };
    let conflicts = if summary.conflict {
        bad(format!("com {}", summary.base))
    } else {
        good("nenhum")
    };

    let heading = Container::new(widgets::strong(
        appearance,
        "O que falta para juntar",
        12.,
        theme.main_text_color(background),
    ))
    .with_padding_left(10.)
    .with_padding_top(7.)
    .with_padding_bottom(7.)
    .with_background(fg_overlay(theme, 5))
    .finish();
    let mut card = column(0.).with_child(heading);
    for (name, (dot, color, text)) in [
        ("Checks", checks),
        ("Comentários", comments),
        ("Aprovações", review),
        ("Conflitos", conflicts),
    ] {
        card.add_child(
            Container::new(status_row(name, dot, color, text, appearance))
                .with_padding_left(10.)
                .with_padding_right(10.)
                .with_padding_top(6.)
                .with_padding_bottom(6.)
                .with_border(Border::top(1.).with_border_fill(theme.outline()))
                .finish(),
        );
    }
    boxed(card.finish(), appearance)
}

fn plural(count: u64, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

fn status_row(
    name: &str,
    dot: ColorU,
    color: Fill,
    text: String,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let name = widgets::label(
        appearance,
        name,
        12.,
        theme.main_text_color(theme.surface_1()),
    );
    row(10.)
        .with_child(widgets::dot(dot, 8.))
        .with_child(Expanded::new(1., name).finish())
        .with_child(widgets::label(appearance, text, 11., color))
        .finish()
}

fn boxed(content: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(content)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(radius(6.))
        .finish()
}

fn tabs(
    panel: &PullRequestsPanel,
    open: &OpenPullRequest,
    page: &Page,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let comments = page.conversations.len() + page.remarks.len();
    let segments = [
        ("Resumo".to_owned(), Tab::Summary),
        (format!("Comentários {comments}"), Tab::Comments),
        (
            format!("Checks {}", page.summary.checks.total()),
            Tab::Checks,
        ),
        (format!("Arquivos {}", page.summary.files), Tab::Files),
    ]
    .map(|(name, tab)| {
        widgets::segment(
            appearance,
            &name,
            open.tab == tab,
            panel.mouse("tab", format!("{tab:?}")),
            Action::SetTab(tab),
        )
    });
    segment_bar(segments, appearance)
}

fn add_comments(
    panel: &PullRequestsPanel,
    open: &OpenPullRequest,
    page: &Page,
    body: &mut Flex,
    appearance: &Appearance,
) {
    if page.conversations.is_empty() && page.remarks.is_empty() {
        body.add_child(nothing("Nenhum comentário ainda.", appearance));
    }
    for (position, conversation) in page.conversations.iter().enumerate() {
        let shown = !conversation.resolved ^ open.toggled_threads.contains(&position);
        body.add_child(conversation_card(
            panel,
            position,
            conversation,
            shown,
            appearance,
        ));
    }
    for remark in &page.remarks {
        body.add_child(remark_card(remark, appearance));
    }
}

fn conversation_card(
    panel: &PullRequestsPanel,
    position: usize,
    conversation: &Conversation,
    shown: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let place = conversation.place.clone();
    let (state, tone) = if conversation.resolved {
        ("Resolvido", Tone::Neutral)
    } else {
        ("Sem resolver", Tone::Warn)
    };
    let outdated = conversation.outdated;
    let heading = Hoverable::new(panel.mouse("thread", position.to_string()), move |mouse| {
        let place = widgets::mono(
            appearance,
            place.clone(),
            11.,
            theme.main_text_color(background),
        );
        let mut row = row(6.).with_child(Expanded::new(1., place).finish());
        if outdated {
            row.add_child(widgets::tag(
                appearance,
                "Linha já mudou",
                Tone::Neutral,
                false,
            ));
        }
        row.add_child(widgets::tag(appearance, state, tone, false));
        card_heading(
            row.finish(),
            if mouse.is_mouse_over_element() { 10 } else { 5 },
            appearance,
        )
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::ToggleThread(position)))
    .finish();
    let mut card = column(0.).with_child(heading);
    if shown {
        let mut remarks = column(8.);
        for remark in &conversation.remarks {
            remarks.add_child(
                column(4.)
                    .with_child(byline(remark, appearance).finish())
                    .with_child(words(&remark.words, appearance))
                    .finish(),
            );
        }
        if conversation.missing > 0 {
            remarks.add_child(widgets::label(
                appearance,
                format!("Mais {} no GitHub.", conversation.missing),
                11.,
                muted,
            ));
        }
        card.add_child(card_body(remarks.finish()));
    }
    boxed(card.finish(), appearance)
}

fn remark_card(remark: &Remark, appearance: &Appearance) -> Box<dyn Element> {
    let mut heading = byline(remark, appearance);
    if let Some(conclusion) = remark.conclusion {
        let (text, tone) = match conclusion {
            Conclusion::Approved => ("Aprovou", Tone::Ok),
            Conclusion::ChangesRequested => ("Pediu mudanças", Tone::Danger),
            Conclusion::Commented => ("Comentou", Tone::Neutral),
            Conclusion::Dismissed => ("Revisão descartada", Tone::Neutral),
        };
        heading.add_child(spacer());
        heading.add_child(widgets::tag(appearance, text, tone, false));
    }
    let mut card = column(0.).with_child(card_heading(heading.finish(), 5, appearance));
    if !remark.words.text.is_empty() {
        card.add_child(card_body(words(&remark.words, appearance)));
    }
    boxed(card.finish(), appearance)
}

fn card_heading(content: Box<dyn Element>, shade: u8, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_padding_top(6.)
        .with_padding_bottom(6.)
        .with_background(fg_overlay(appearance.theme(), shade))
        .finish()
}

fn card_body(content: Box<dyn Element>) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(10.)
        .with_padding_right(10.)
        .with_padding_top(9.)
        .with_padding_bottom(9.)
        .finish()
}

fn byline(remark: &Remark, appearance: &Appearance) -> Flex {
    let theme = appearance.theme();
    let background = theme.surface_1();
    row(8.)
        .with_child(widgets::strong(
            appearance,
            remark.author.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            ago(remark.at, Utc::now()),
            10.,
            theme.sub_text_color(background),
        ))
}

fn words(words: &Words, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.main_text_color(theme.surface_1());
    match &words.formatted {
        Some(formatted) => FormattedTextElement::new_arc(
            formatted.clone(),
            TEXT_SIZE,
            appearance.ui_font_family(),
            appearance.monospace_font_family(),
            color.into(),
            Default::default(),
        )
        .with_line_height_ratio(1.4)
        .register_default_click_handlers(|link: HyperlinkUrl, ctx, _| {
            ctx.dispatch_typed_action(Action::OpenLink(link.url));
        })
        .finish(),
        None => widgets::paragraph(appearance, words.text.clone(), TEXT_SIZE, color),
    }
}

fn add_checks(panel: &PullRequestsPanel, page: &Page, body: &mut Flex, appearance: &Appearance) {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    if page.checks.is_empty() {
        body.add_child(nothing("Nenhum check neste commit.", appearance));
        return;
    }
    let mut list = column(2.);
    for (position, check) in page.checks.iter().enumerate() {
        let (dot, color) = match check.outcome {
            CheckOutcome::Failed => (RED_DOT, Fill::Solid(RED_TEXT)),
            CheckOutcome::Running => (AMBER_DOT, Fill::Solid(AMBER_TEXT)),
            CheckOutcome::Passed => (GREEN_DOT, Fill::Solid(GREEN_TEXT)),
            CheckOutcome::Skipped => (GRAY_DOT, muted),
        };
        let name = match &check.workflow {
            Some(workflow) => format!("{workflow} / {}", check.name),
            None => check.name.clone(),
        };
        let outcome = check.outcome.label();
        let line = move |hovered: bool| {
            let row = status_row(&name, dot, color, outcome.to_owned(), appearance);
            let mut line = Container::new(row)
                .with_padding_left(8.)
                .with_padding_right(8.)
                .with_padding_top(6.)
                .with_padding_bottom(6.)
                .with_corner_radius(radius(4.));
            if hovered {
                line = line.with_background(fg_overlay(theme, 8));
            }
            line.finish()
        };
        match check.url.clone() {
            Some(url) => list.add_child(
                Hoverable::new(panel.mouse("check", position.to_string()), move |mouse| {
                    line(mouse.is_mouse_over_element())
                })
                .with_cursor(Cursor::PointingHand)
                .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::OpenLink(url.clone())))
                .finish(),
            ),
            None => list.add_child(line(false)),
        }
    }
    body.add_child(list.finish());
    add_rest(
        page.summary.checks.total(),
        page.checks.len(),
        body,
        appearance,
    );
}

fn add_files(page: &Page, body: &mut Flex, appearance: &Appearance) {
    let theme = appearance.theme();
    let color = theme.main_text_color(theme.surface_1());
    let mut list = column(6.);
    for file in &page.files {
        let path = widgets::mono(appearance, file.path.clone(), 11., color);
        list.add_child(
            row(8.)
                .with_child(Expanded::new(1., path).finish())
                .with_children(changes(file.additions, file.deletions, appearance))
                .finish(),
        );
    }
    body.add_child(list.finish());
    add_rest(page.summary.files, page.files.len(), body, appearance);
}

/// Tells how many are only on GitHub.
fn add_rest(total: u64, shown: usize, body: &mut Flex, appearance: &Appearance) {
    let missing = total.saturating_sub(shown as u64);
    if missing > 0 {
        body.add_child(nothing(&format!("Mais {missing} no GitHub."), appearance));
    }
}

fn nothing(text: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    widgets::label(
        appearance,
        text,
        11.,
        theme.sub_text_color(theme.surface_1()),
    )
}
