use chrono::Utc;
use kikito_pull_requests::{
    Answer, Failure, LinkedEntry, OpenPullRequests, Overview, PullRequest, Reference, Repository,
    RepositoryEntry, Situation, ago,
};
use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, Resizable, Wrap,
};
use warpui::platform::Cursor;

use super::super::environments::{GRAY_DOT, RED_DOT};
use super::super::panel_widgets::{
    self as widgets, AMBER_DOT, AMBER_TEXT, ButtonVariant, GREEN_DOT, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::{Filter, PullRequestsAction as Action, PullRequestsPanel, detail};
use crate::appearance::Appearance;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 380.;
/// Keeps part of the terminal in sight beside the project list.
const ROOM_FOR_THE_REST: f32 = 520.;
const PURPLE_DOT: ColorU = ColorU {
    r: 0x8B,
    g: 0x6F,
    b: 0xD6,
    a: 0xFF,
};
const PURPLE_TEXT: ColorU = ColorU {
    r: 0xB9,
    g: 0xA5,
    b: 0xEE,
    a: 0xFF,
};

pub(super) fn render(
    panel: &PullRequestsPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    let width = match &panel.open {
        Some(open) => {
            content.add_child(detail::header(panel, open, appearance));
            add_messages(panel, &mut content, appearance);
            detail::add_page(panel, open, &mut content, appearance);
            &panel.detail_width
        }
        None => {
            content.add_child(header(panel, appearance));
            add_messages(panel, &mut content, appearance);
            content.add_child(Expanded::new(1., list_page(panel, appearance)).finish());
            if panel.folder.is_some() {
                content.add_child(link_bar(panel, appearance, app));
            }
            &panel.list_width
        }
    };
    Resizable::new(
        width.clone(),
        Container::new(content.finish())
            .with_background(theme.surface_1())
            .with_border(Border::left(1.).with_border_fill(theme.outline()))
            .finish(),
    )
    .with_dragbar_side(DragBarSide::Left)
    .on_resize(|ctx, _| ctx.notify())
    .with_bounds_callback(Box::new(|window| {
        let maximum = (window.x() - ROOM_FOR_THE_REST).max(MINIMUM_WIDTH);
        (MINIMUM_WIDTH, maximum)
    }))
    .finish()
}

fn add_messages(panel: &PullRequestsPanel, content: &mut Flex, appearance: &Appearance) {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let messages = [
        (&panel.error, Fill::Solid(RED_TEXT)),
        (&panel.notice, muted),
    ];
    for (message, color) in messages {
        if let Some(message) = message {
            content.add_child(padded(
                widgets::paragraph(appearance, message, 11., color),
                8.,
                0.,
            ));
        }
    }
}

/// The 40px bar on top of the panel.
pub(super) fn header_bar(row: Flex, left: f32, appearance: &Appearance) -> Box<dyn Element> {
    ConstrainedBox::new(
        Container::new(row.finish())
            .with_padding_left(left)
            .with_padding_right(8.)
            .with_border(Border::bottom(1.).with_border_fill(appearance.theme().outline()))
            .finish(),
    )
    .with_height(HEADER_HEIGHT)
    .finish()
}

fn header(panel: &PullRequestsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let mut row = row(8.)
        .with_child(sized_icon(Icon::GitPullRequest, muted, 14.))
        .with_child(widgets::strong(
            appearance,
            "Pull requests",
            13.,
            theme.main_text_color(background),
        ));
    let waiting = match &panel.overview {
        Some(Ok(overview)) => mine(overview)
            .filter(|pull_request| pull_request.situation().needs_author())
            .count(),
        _ => 0,
    };
    match waiting {
        0 => {}
        1 => row.add_child(widgets::tag(
            appearance,
            "1 pede atenção",
            Tone::Warn,
            false,
        )),
        _ => row.add_child(widgets::tag(
            appearance,
            &format!("{waiting} pedem atenção"),
            Tone::Warn,
            false,
        )),
    }
    let age = if panel.reading {
        Some("atualizando…".to_owned())
    } else {
        panel.read_at.map(|read_at| ago(read_at, Utc::now()))
    };
    row.add_child(spacer());
    if let Some(age) = age {
        row.add_child(widgets::label(appearance, age, 10., muted));
    }
    row.add_child(refresh_button(panel, appearance));
    row.add_child(close_button(panel, appearance));
    header_bar(row, 14., appearance)
}

pub(super) fn refresh_button(
    panel: &PullRequestsPanel,
    appearance: &Appearance,
) -> Box<dyn Element> {
    widgets::icon_button(
        appearance,
        Icon::Refresh,
        panel.mouse("header", "refresh"),
        Action::Refresh,
        Some("Atualizar"),
        false,
    )
}

pub(super) fn close_button(panel: &PullRequestsPanel, appearance: &Appearance) -> Box<dyn Element> {
    widgets::icon_button(
        appearance,
        Icon::X,
        panel.mouse("header", "close"),
        Action::Close,
        Some("Fechar painel"),
        false,
    )
}

/// Of the account that reads each repository.
fn mine(overview: &Overview) -> impl Iterator<Item = &PullRequest> {
    overview
        .repositories
        .iter()
        .filter_map(|entry| match &entry.answer {
            Answer::Ready { login, value, .. } => Some((login, value)),
            Answer::ChooseAccount | Answer::Failed { .. } => None,
        })
        .flat_map(|(login, value)| {
            value
                .pull_requests
                .iter()
                .filter(move |pull_request| is_mine(pull_request, login))
        })
}

fn is_mine(pull_request: &PullRequest, login: &str) -> bool {
    pull_request.author.eq_ignore_ascii_case(login)
}

fn list_page(panel: &PullRequestsPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    if panel.folder.is_none() {
        return centered(
            "Abra um projeto para ver os pull requests dele.",
            muted,
            appearance,
        );
    }
    let overview = match &panel.overview {
        None => return centered("Consultando o GitHub…", muted, appearance),
        Some(Err(failure)) => return failure_page(panel, failure, appearance),
        Some(Ok(overview)) => overview,
    };
    if overview.repositories.is_empty() && overview.links.is_empty() {
        return empty(
            "Nenhum repositório do GitHub",
            "Procuro na pasta do projeto e até duas pastas abaixo. Você ainda pode vincular um pull \
             request pelo link.",
            None,
            appearance,
        );
    }

    let mut list = column(7.).with_child(filter_bar(panel, overview, appearance));
    let mut shown = false;
    for entry in &overview.repositories {
        shown |= add_repository(panel, overview, entry, &mut list, appearance);
    }
    if !overview.linked.is_empty() {
        shown = true;
        list.add_child(section_title(
            "Vinculados de outros lugares",
            &overview.linked.len().to_string(),
            None,
            appearance,
        ));
        for entry in &overview.linked {
            add_linked(panel, entry, &mut list, appearance);
        }
    }
    if !shown {
        list.add_child(nothing_here(panel, overview, appearance));
    }
    let list = Container::new(list.finish())
        .with_uniform_padding(12.)
        .finish();
    widgets::scrollable(appearance, panel.list_scroll.clone(), list)
}

fn filter_bar(
    panel: &PullRequestsPanel,
    overview: &Overview,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let open: u64 = overview
        .repositories
        .iter()
        .map(|entry| match &entry.answer {
            Answer::Ready { value, .. } => value.total,
            Answer::ChooseAccount | Answer::Failed { .. } => 0,
        })
        .sum();
    let segments = [
        ("Meus", mine(overview).count() as u64, Filter::Mine),
        ("Todos", open, Filter::All),
        ("Vinculados", overview.links.len() as u64, Filter::Linked),
    ]
    .map(|(name, count, filter)| {
        widgets::segment(
            appearance,
            &format!("{name} {count}"),
            panel.filter == filter,
            panel.mouse("filter", name),
            Action::SetFilter(filter),
        )
    });
    segment_bar(segments, appearance)
}

pub(super) fn segment_bar(
    segments: impl IntoIterator<Item = Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.)
        .with_children(segments)
        .finish();
    let segments = Container::new(segments)
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    row(0.).with_child(segments).finish()
}

/// Adds the repository when the filter leaves something of it to show.
fn add_repository(
    panel: &PullRequestsPanel,
    overview: &Overview,
    entry: &RepositoryEntry,
    list: &mut Flex,
    appearance: &Appearance,
) -> bool {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let repository = &entry.repository;
    let name = repository.to_string();
    let asks = matches!(entry.answer, Answer::ChooseAccount)
        || panel.choosing.as_ref() == Some(repository);
    match &entry.answer {
        Answer::ChooseAccount => {
            list.add_child(section_title(&name, "", None, appearance));
        }
        Answer::Failed { login, message } => {
            let login = login.as_deref().map(|login| (repository, login));
            list.add_child(account_title(
                panel,
                &name,
                "",
                login,
                &entry.logins,
                appearance,
            ));
            list.add_child(problem(message, appearance));
        }
        Answer::Ready {
            login,
            value,
            problem: failure,
        } => {
            let shown: Vec<&PullRequest> = value
                .pull_requests
                .iter()
                .filter(|pull_request| match panel.filter {
                    Filter::Mine => is_mine(pull_request, login),
                    Filter::All => true,
                    Filter::Linked => overview.links.contains(&pull_request.reference),
                })
                .collect();
            if shown.is_empty() && failure.is_none() && !asks {
                return false;
            }
            list.add_child(account_title(
                panel,
                &name,
                &open_count(value),
                Some((repository, login)),
                &entry.logins,
                appearance,
            ));
            if let Some(failure) = failure {
                list.add_child(problem(
                    &format!("Não consegui atualizar. {failure}"),
                    appearance,
                ));
            }
            if asks {
                list.add_child(account_question(
                    panel,
                    repository,
                    &entry.logins,
                    appearance,
                ));
            }
            for pull_request in &shown {
                let linked = overview.links.contains(&pull_request.reference);
                list.add_child(card(panel, pull_request, linked, appearance));
            }
            let missing = value.total.saturating_sub(value.pull_requests.len() as u64);
            if panel.filter == Filter::All && missing > 0 {
                list.add_child(widgets::label(
                    appearance,
                    format!("Mais {missing} antigos no GitHub."),
                    11.,
                    muted,
                ));
            }
            return true;
        }
    }
    if asks {
        list.add_child(account_question(
            panel,
            repository,
            &entry.logins,
            appearance,
        ));
    }
    true
}

fn open_count(open: &OpenPullRequests) -> String {
    match open.total {
        1 => "1 aberto".to_owned(),
        total => format!("{total} abertos"),
    }
}

fn add_linked(
    panel: &PullRequestsPanel,
    entry: &LinkedEntry,
    list: &mut Flex,
    appearance: &Appearance,
) {
    let repository = &entry.reference.repository;
    match &entry.answer {
        Answer::Ready { value, .. } => list.add_child(card(panel, value, true, appearance)),
        Answer::ChooseAccount => {
            list.add_child(broken_link(panel, &entry.reference, appearance));
            list.add_child(account_question(
                panel,
                repository,
                &entry.logins,
                appearance,
            ));
        }
        Answer::Failed { message, .. } => {
            list.add_child(broken_link(panel, &entry.reference, appearance));
            list.add_child(problem(message, appearance));
            if entry.logins.len() > 1 {
                list.add_child(account_question(
                    panel,
                    repository,
                    &entry.logins,
                    appearance,
                ));
            }
        }
    }
}

/// A linked pull request that could not be read, with the way to take it off the list.
fn broken_link(
    panel: &PullRequestsPanel,
    reference: &Reference,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let name = widgets::label(
        appearance,
        format!("{} #{}", reference.repository, reference.number),
        12.,
        theme.main_text_color(theme.surface_1()),
    );
    row(8.)
        .with_child(Expanded::new(1., name).finish())
        .with_child(widgets::button(
            appearance,
            None,
            "Desvincular",
            ButtonVariant::Naked,
            panel.mouse("unlink", reference.url()),
            Action::ToggleLink(reference.clone()),
        ))
        .finish()
}

fn section_title(
    name: &str,
    count: &str,
    end: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let row = row(8.)
        .with_child(widgets::label(appearance, name, 11., muted))
        .with_child(widgets::label(
            appearance,
            count,
            10.,
            theme.hint_text_color(theme.surface_1()),
        ))
        .with_child(spacer())
        .with_children(end);
    Container::new(row.finish()).with_padding_top(4.).finish()
}

/// The title of a repository, whose account can be changed when there is another one.
fn account_title(
    panel: &PullRequestsPanel,
    name: &str,
    count: &str,
    account: Option<(&Repository, &str)>,
    logins: &[String],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let end = account
        .filter(|_| logins.len() > 1)
        .map(|(repository, login)| {
            widgets::toggle_pill(
                appearance,
                &format!("conta {login}"),
                panel.choosing.as_ref() == Some(repository),
                panel.mouse("account", name),
                Action::ChangeAccount(repository.clone()),
            )
        });
    section_title(name, count, end, appearance)
}

pub(super) fn account_question(
    panel: &PullRequestsPanel,
    repository: &Repository,
    logins: &[String],
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let owner = &repository.owner;
    let mut buttons = Wrap::row().with_spacing(6.).with_run_spacing(6.);
    for login in logins {
        buttons.add_child(widgets::button(
            appearance,
            None,
            login,
            ButtonVariant::Outline,
            panel.mouse("choose", format!("{repository} {login}")),
            Action::ChooseAccount {
                repository: repository.clone(),
                login: login.clone(),
            },
        ));
    }
    let question = column(8.)
        .with_child(widgets::paragraph(
            appearance,
            format!("Qual conta do GitHub usar em {owner}?"),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(buttons.finish())
        .with_child(widgets::paragraph(
            appearance,
            format!(
                "Vale para todos os repositórios de {owner}. Nenhuma outra conta é tentada ali."
            ),
            11.,
            theme.sub_text_color(background),
        ))
        .finish();
    widgets::outlined_row(appearance, question)
}

fn card(
    panel: &PullRequestsPanel,
    pull_request: &PullRequest,
    linked: bool,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let reference = pull_request.reference.clone();
    let situation = pull_request.situation();
    let (dot, tone) = colors(situation, muted);
    let facts = format!(
        "{} · {} · +{} −{} · {} → {}",
        ago(pull_request.updated_at, Utc::now()),
        pull_request.author,
        pull_request.additions,
        pull_request.deletions,
        pull_request.head,
        pull_request.base,
    );
    let number = format!("#{}", pull_request.reference.number);
    let title = pull_request.title.clone();
    let key = reference.url();
    Hoverable::new(panel.mouse("card", key), move |mouse| {
        let title = widgets::strong(
            appearance,
            title.clone(),
            12.,
            theme.main_text_color(background),
        );
        let mut first = row(6.)
            .with_child(widgets::dot(dot, 8.))
            .with_child(widgets::mono(appearance, number.clone(), 11., muted))
            .with_child(Expanded::new(1., title).finish());
        if linked {
            first.add_child(sized_icon(Icon::Link, muted, 12.));
        }
        let rest = column(3.)
            .with_child(widgets::label(appearance, situation.label(), 11., tone))
            .with_child(widgets::mono(appearance, facts.clone(), 10., muted))
            .finish();
        let content = column(3.)
            .with_child(first.finish())
            .with_child(Container::new(rest).with_padding_left(14.).finish())
            .finish();
        let mut container = Container::new(content)
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(8.)
            .with_padding_bottom(8.)
            .with_border(Border::all(1.).with_border_fill(theme.outline()))
            .with_corner_radius(radius(6.));
        if mouse.is_mouse_over_element() {
            container = container.with_background(fg_overlay(theme, 8));
        }
        container.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(Action::Open(reference.clone())))
    .finish()
}

/// Of the dot and of the words.
pub(super) fn colors(situation: Situation, muted: Fill) -> (ColorU, Fill) {
    match situation {
        Situation::Merged => (PURPLE_DOT, Fill::Solid(PURPLE_TEXT)),
        Situation::Closed | Situation::Draft { .. } => (GRAY_DOT, muted),
        Situation::Conflict | Situation::ChecksFailed(_) => (RED_DOT, Fill::Solid(RED_TEXT)),
        Situation::ChecksRunning(_)
        | Situation::OpenThreads(_)
        | Situation::ChangesRequested
        | Situation::AwaitingReview => (AMBER_DOT, Fill::Solid(AMBER_TEXT)),
        Situation::Ready => (GREEN_DOT, Fill::Solid(GREEN_TEXT)),
    }
}

fn nothing_here(
    panel: &PullRequestsPanel,
    overview: &Overview,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let (title, text) = match panel.filter {
        Filter::Mine => (
            "Nenhum pull request seu aberto",
            "Os de outras pessoas ficam em Todos.",
        ),
        Filter::All => (
            "Nenhum pull request aberto",
            "Quando alguém abrir um, ele aparece aqui.",
        ),
        Filter::Linked => (
            "Nenhum pull request vinculado",
            "Cole um link aqui embaixo ou peça a um agente para vincular.",
        ),
    };
    let others = overview
        .repositories
        .iter()
        .any(|entry| matches!(&entry.answer, Answer::Ready { value, .. } if value.total > 0));
    let button = (panel.filter == Filter::Mine && others).then(|| {
        widgets::button(
            appearance,
            None,
            "Ver todos",
            ButtonVariant::Outline,
            panel.mouse("empty", "all"),
            Action::SetFilter(Filter::All),
        )
    });
    empty(title, text, button, appearance)
}

pub(super) fn failure_page(
    panel: &PullRequestsPanel,
    failure: &Failure,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let retry = widgets::button(
        appearance,
        None,
        "Tentar de novo",
        ButtonVariant::Outline,
        panel.mouse("empty", "retry"),
        Action::Refresh,
    );
    let (title, text) = match failure {
        Failure::MissingGh => (
            "Falta o GitHub CLI",
            "O Kikito lê os pull requests pelo programa gh. Instale em cli.github.com e entre na \
             sua conta com gh auth login."
                .to_owned(),
        ),
        Failure::SignedOut => (
            "Entre no GitHub",
            "O programa gh está sem conta. Rode gh auth login em um terminal.".to_owned(),
        ),
        Failure::Other(message) => ("Não consegui consultar", message.clone()),
    };
    empty(title, &text, Some(retry), appearance)
}

fn empty(
    title: &str,
    text: &str,
    button: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let content = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(Icon::GitPullRequest, muted, 16.))
        .with_child(widgets::strong(
            appearance,
            title,
            13.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::paragraph(appearance, text, 12., muted))
        .with_children(button)
        .finish();
    Align::new(Container::new(content).with_uniform_padding(24.).finish()).finish()
}

pub(super) fn centered(text: &str, color: Fill, appearance: &Appearance) -> Box<dyn Element> {
    Align::new(padded(
        widgets::paragraph(appearance, text, 12., color),
        20.,
        20.,
    ))
    .finish()
}

pub(super) fn problem(message: &str, appearance: &Appearance) -> Box<dyn Element> {
    widgets::paragraph(appearance, message, 11., Fill::Solid(RED_TEXT))
}

fn link_bar(
    panel: &PullRequestsPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let focused = panel.link_input.is_focused(app);
    let row = row(8.)
        .with_child(
            Expanded::new(1., widgets::field(appearance, &panel.link_input, focused)).finish(),
        )
        .with_child(widgets::button(
            appearance,
            Some(Icon::Link),
            "Vincular",
            ButtonVariant::Outline,
            panel.mouse("link", "typed"),
            Action::LinkTyped,
        ))
        .finish();
    footer(row, appearance)
}

pub(super) fn footer(content: Box<dyn Element>, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(12.)
        .with_padding_right(12.)
        .with_padding_top(10.)
        .with_padding_bottom(10.)
        .with_border(Border::top(1.).with_border_fill(appearance.theme().outline()))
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

pub(super) fn spacer() -> Box<dyn Element> {
    Expanded::new(1., Flex::row().finish()).finish()
}

pub(super) fn padded(content: Box<dyn Element>, top: f32, bottom: f32) -> Box<dyn Element> {
    Container::new(content)
        .with_padding_left(14.)
        .with_padding_right(14.)
        .with_padding_top(top)
        .with_padding_bottom(bottom)
        .finish()
}
