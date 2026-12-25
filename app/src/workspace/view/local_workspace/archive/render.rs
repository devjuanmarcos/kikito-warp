use chrono::{DateTime, Datelike as _, Local, NaiveDate};
use kikito_conversation::{Author, Excerpt, Found, Results};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Highlight, Hoverable, MainAxisSize, ParentElement, Resizable, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::platform::Cursor;

use super::super::claude_accounts::{account_bar, account_name};
use super::super::panel_widgets::{self as widgets, AMBER_TEXT, RED_TEXT};
use super::super::project_folders::{ProjectFolder, folder_label, owner, project_folders};
use super::super::ws_style::{fg_overlay, radius, sized_icon};
use super::{ArchiveAction, ArchivePanel};
use crate::appearance::Appearance;
use crate::containers::Scope;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 340.;

pub(super) fn render(
    panel: &ArchivePanel,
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
        ArchiveAction::SetAccount,
    );
    if let Some(accounts) = accounts {
        content.add_child(padded(accounts, 14., 10., 0.));
    }
    content.add_child(padded(
        widgets::text_input(
            appearance,
            &panel.search_input,
            panel.search_input.is_focused(app),
        ),
        14.,
        10.,
        8.,
    ));
    for (text, color) in [(&panel.notice, AMBER_TEXT), (&panel.error, RED_TEXT)] {
        if let Some(text) = text {
            content.add_child(padded(
                widgets::paragraph(appearance, text, 11., Fill::Solid(color)),
                14.,
                0.,
                8.,
            ));
        }
    }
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

fn body(panel: &ArchivePanel, appearance: &Appearance, app: &AppContext) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let centered = |text: &str| {
        Align::new(padded(
            widgets::paragraph(appearance, text, 12., muted),
            20.,
            0.,
            0.,
        ))
        .finish()
    };
    let has_query = !panel.search.trim().is_empty();
    let Some(results) = &panel.results else {
        return if panel.searching {
            centered("Lendo as conversas do Claude… A primeira vez demora mais.")
        } else {
            Flex::row().finish()
        };
    };
    if results.conversations.is_empty() {
        let one_account = panel.account.is_some();
        return centered(match (has_query, panel.scope, one_account) {
            (true, Scope::Project, _) => {
                "Nada encontrado neste projeto. Tente em \"Todos\" ou com menos palavras."
            }
            (true, Scope::All, true) => {
                "Nada encontrado nesta conta. Tente em \"Todas as contas\" ou com menos palavras."
            }
            (true, Scope::All, false) => "Nada encontrado. Tente com menos palavras.",
            (false, Scope::Project, true) => {
                "Nenhuma conversa do Claude neste projeto com esta conta."
            }
            (false, Scope::Project, false) => "Nenhuma conversa do Claude neste projeto.",
            (false, Scope::All, true) => "Nenhuma conversa do Claude nesta conta.",
            (false, Scope::All, false) => "Nenhuma conversa do Claude neste computador.",
        });
    }

    let projects = project_folders(panel.workspace_model.as_ref(app));
    let today = Local::now().date_naive();
    let mut list = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(widgets::overline(appearance, &summary(results, has_query)));
    for found in &results.conversations {
        list.add_child(card(panel, found, &projects, today, appearance));
    }
    widgets::scrollable(
        appearance,
        panel.scroll.clone(),
        padded(list.finish(), 14., 4., 14.),
    )
}

fn summary(results: &Results, has_query: bool) -> String {
    let shown = results.conversations.len();
    let found = match (has_query, results.total) {
        (false, _) => return "Mais recentes".to_owned(),
        (true, 1) => "1 conversa".to_owned(),
        (true, total) => format!("{total} conversas"),
    };
    if shown < results.total {
        format!("{found} · as {shown} mais recentes")
    } else {
        found
    }
}

fn card(
    panel: &ArchivePanel,
    found: &Found,
    projects: &[ProjectFolder],
    today: NaiveDate,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let project = owner(&found.folder, projects).map_or_else(
        || folder_label(&found.folder),
        |project| project.name.clone(),
    );
    let mut detail = project;
    if panel.account.is_none()
        && panel.accounts.len() > 1
        && let Some(account) = account_name(&panel.accounts, &found.claude)
    {
        detail.push_str(&format!(" · {account}"));
    }
    detail.push_str(&format!(" · {}", when(found.time, today)));
    if found.matches > found.excerpts.len() {
        detail.push_str(&format!(" · {} mensagens", found.matches));
    }
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(3.)
        .with_child(widgets::strong(
            appearance,
            found.name.clone(),
            12.,
            theme.main_text_color(background),
        ))
        .with_child(widgets::label(
            appearance,
            detail,
            10.,
            theme.hint_text_color(background),
        ));
    for excerpt in &found.excerpts {
        column.add_child(excerpt_text(excerpt, appearance));
    }
    let content = column.finish();
    let hover = fg_overlay(theme, 5);
    let outline = theme.outline();
    let action = ArchiveAction::Reopen {
        claude: found.claude.clone(),
        session: found.session.clone(),
        folder: found.folder.clone(),
    };
    let state = panel.mouse(
        "conversation",
        &found.claude.join(&found.session).to_string_lossy(),
    );
    let hovered = state.lock().unwrap().is_mouse_over_element();
    Hoverable::new(state, move |_| {
        let mut card = Container::new(content)
            .with_uniform_padding(10.)
            .with_border(Border::all(1.).with_border_fill(outline))
            .with_corner_radius(radius(6.));
        if hovered {
            card = card.with_background(hover);
        }
        card.finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

fn excerpt_text(excerpt: &Excerpt, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let author = match excerpt.author {
        Author::Person => "Você: ",
        Author::Claude => "Claude: ",
    };
    let shift = author.chars().count();
    let marks = excerpt.marks.iter().map(|mark| mark + shift).collect();
    Text::new(
        format!("{author}{}", excerpt.text),
        appearance.ui_font_family(),
        11.,
    )
    .with_color(theme.sub_text_color(background).into())
    .with_single_highlight(
        Highlight::new()
            .with_properties(Properties::default().weight(Weight::Bold))
            .with_foreground_color(theme.main_text_color(background).into()),
        marks,
    )
    .finish()
}

pub(in crate::workspace::view::local_workspace) fn when(
    time: DateTime<Local>,
    today: NaiveDate,
) -> String {
    let day = time.date_naive();
    if day == today {
        format!("hoje, {}", time.format("%H:%M"))
    } else if Some(day) == today.pred_opt() {
        format!("ontem, {}", time.format("%H:%M"))
    } else if day.year() == today.year() {
        time.format("%d/%m").to_string()
    } else {
        time.format("%d/%m/%Y").to_string()
    }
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

fn header(panel: &ArchivePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::History,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(widgets::strong(
            appearance,
            "Conversas do Claude",
            13.,
            theme.main_text_color(background),
        ))
        .with_child(spacer())
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            ArchiveAction::Close,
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

fn scope_bar(panel: &ArchivePanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut segments = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.);
    for (label, scope) in [("Todos", Scope::All), ("Este projeto", Scope::Project)] {
        segments.add_child(widgets::segment(
            appearance,
            label,
            panel.scope == scope,
            panel.mouse("scope", label),
            ArchiveAction::SetScope(scope),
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

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
