use std::path::Path;

use chrono::{Local, NaiveDate};
use kikito_copies::{Inspection, SavedCopy, WorkingCopy};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CrossAxisAlignment, DragBarSide, Element, Expanded,
    Flex, Hoverable, MainAxisSize, ParentElement, Resizable, Wrap,
};
use warpui::platform::Cursor;

use super::super::archive::when;
use super::super::panel_widgets::{
    self as widgets, AMBER_TEXT, ButtonVariant, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{radius, sized_icon};
use super::form::Form;
use super::{CopiesAction, CopiesPanel, Question, compare_render};
use crate::appearance::Appearance;

const HEADER_HEIGHT: f32 = 40.;
const MINIMUM_WIDTH: f32 = 340.;
/// Names shown before "e mais N".
const SHOWN_NAMES: usize = 5;
/// Files offered by name to a new copy.
const SHOWN_FILES: usize = 10;

pub(super) fn render(
    panel: &CopiesPanel,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(header(panel, appearance));
    for (text, color) in [(&panel.notice, GREEN_TEXT), (&panel.error, RED_TEXT)] {
        if let Some(text) = text {
            content.add_child(padded(
                widgets::paragraph(appearance, text, 11., Fill::Solid(color)),
                14.,
                10.,
                0.,
            ));
        }
    }
    if panel.joined.is_some() {
        let undo = button_row().with_child(widgets::button(
            appearance,
            None,
            "Desfazer a junção",
            ButtonVariant::Outline,
            panel.mouse("join", "undo"),
            CopiesAction::UndoJoin,
        ));
        content.add_child(padded(undo.finish(), 14., 8., 0.));
    }
    let (body, footer) = match (&panel.form, &panel.comparison) {
        (Some(form), _) => (
            form_page(panel, form, appearance, app),
            Some(form_footer(panel, appearance)),
        ),
        (None, Some(comparison)) => (
            compare_render::page(panel, comparison, appearance, app),
            Some(compare_render::footer(panel, comparison, appearance)),
        ),
        (None, None) => (body(panel, appearance), None),
    };
    content.add_child(Expanded::new(1., body).finish());
    if let Some(footer) = footer {
        content.add_child(footer);
    }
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

fn body(panel: &CopiesPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let Some(overview) = &panel.overview else {
        return if panel.loading {
            Align::new(widgets::label(appearance, "Lendo as cópias…", 12., muted)).finish()
        } else {
            Flex::row().finish()
        };
    };
    let today = Local::now().date_naive();
    let mut list = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(list_header(panel, appearance));
    for copy in &overview.copies {
        list.add_child(copy_card(
            panel,
            copy,
            overview.base.as_deref(),
            today,
            appearance,
        ));
    }
    if overview.copies.len() < 2 {
        list.add_child(widgets::paragraph(
            appearance,
            "Este projeto só tem a pasta principal. Uma cópia (worktree) deixa um agente \
             trabalhar em outra branch sem mexer nos seus arquivos.",
            11.,
            muted,
        ));
    }
    if !overview.saved.is_empty() {
        list.add_child(padded(
            widgets::overline(appearance, "Guardadas na limpeza"),
            0.,
            10.,
            0.,
        ));
        for saved in &overview.saved {
            list.add_child(saved_card(panel, saved, today, appearance));
        }
    }
    widgets::scrollable(
        appearance,
        panel.scroll.clone(),
        padded(list.finish(), 14., 12., 14.),
    )
}

fn copy_card(
    panel: &CopiesPanel,
    copy: &WorkingCopy,
    base: Option<&str>,
    today: NaiveDate,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let key = copy.folder.to_string_lossy();
    let has_terminal = !copy.missing && panel.has_terminal(&copy.folder);
    let time = copy
        .state
        .as_ref()
        .ok()
        .and_then(|state| state.last_activity)
        .map(|time| when(time, today));
    let mut column = card_column()
        .with_child(card_title(copy.branch.as_deref(), time, appearance))
        .with_child(widgets::mono(
            appearance,
            short_path(&copy.folder),
            10.,
            theme.hint_text_color(background),
        ));
    let mut tags = Wrap::row().with_spacing(4.).with_run_spacing(4.);
    let install = panel.installs.get(&copy.folder);
    let installing = install.is_some() && panel.installing.contains(&copy.folder);
    let lacks = lacks(&copy.lacking, install.is_some() && !installing);
    let mut texts = tags_of(copy, base, has_terminal);
    if installing {
        texts.push(("Instalando dependências".to_owned(), Tone::Warn));
    }
    if let Some(lacks) = &lacks {
        texts.push((lacks.clone(), Tone::Warn));
    }
    for (text, tone) in texts {
        tags.add_child(widgets::tag(appearance, &text, tone, false));
    }
    column.add_child(padded(tags.finish(), 0., 3., 0.));
    if let Err(problem) = &copy.state {
        column.add_child(widgets::paragraph(
            appearance,
            problem,
            10.,
            Fill::Solid(AMBER_TEXT),
        ));
    }

    match &panel.question {
        Some(Question::Clean { folder, inspection }) if *folder == copy.folder => {
            column.add_child(padded(
                widgets::paragraph(
                    appearance,
                    clean_question(inspection),
                    11.,
                    theme.main_text_color(background),
                ),
                0.,
                6.,
                0.,
            ));
            if !inspection.lost.is_empty() {
                column.add_child(widgets::paragraph(
                    appearance,
                    lost_warning(&inspection.lost),
                    11.,
                    Fill::Solid(AMBER_TEXT),
                ));
            }
            column.add_child(confirmation(
                panel,
                &key,
                "Limpar cópia",
                CopiesAction::Clean(folder.clone()),
                appearance,
            ));
        }
        Some(Question::Clean { .. } | Question::Discard(_)) | None => {
            let mut buttons = button_row();
            if copy.missing {
                if copy.locked.is_none() {
                    buttons.add_child(widgets::button(
                        appearance,
                        None,
                        "Tirar da lista",
                        ButtonVariant::Outline,
                        panel.mouse("forget", &key),
                        CopiesAction::Forget(copy.folder.clone()),
                    ));
                }
            } else {
                if lacks.is_some() && !panel.working {
                    buttons.add_child(widgets::button(
                        appearance,
                        None,
                        "Preparar",
                        ButtonVariant::Primary,
                        panel.mouse("prepare", &key),
                        CopiesAction::Prepare(copy.folder.clone()),
                    ));
                }
                buttons.add_child(widgets::button(
                    appearance,
                    Some(Icon::Terminal),
                    "Abrir terminal",
                    ButtonVariant::Outline,
                    panel.mouse("open", &key),
                    CopiesAction::OpenTerminal(copy.folder.clone()),
                ));
                if can_compare(copy) && !panel.working {
                    buttons.add_child(widgets::button(
                        appearance,
                        None,
                        "Comparar",
                        ButtonVariant::Outline,
                        panel.mouse("compare", &key),
                        CopiesAction::Compare(copy.folder.clone()),
                    ));
                }
                if can_clean(panel.folder.as_deref(), copy, has_terminal) && !panel.working {
                    buttons.add_child(widgets::button(
                        appearance,
                        None,
                        "Limpar…",
                        ButtonVariant::Naked,
                        panel.mouse("clean", &key),
                        CopiesAction::AskClean(copy.folder.clone()),
                    ));
                }
            }
            column.add_child(padded(buttons.finish(), 0., 6., 0.));
        }
    }
    widgets::outlined_row(appearance, column.finish())
}

fn saved_card(
    panel: &CopiesPanel,
    saved: &SavedCopy,
    today: NaiveDate,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut column = card_column()
        .with_child(card_title(
            saved.branch.as_deref(),
            Some(format!("limpa {}", when(saved.time, today))),
            appearance,
        ))
        .with_child(widgets::mono(
            appearance,
            short_path(&saved.folder),
            10.,
            theme.hint_text_color(background),
        ));
    let kept = match saved.files {
        0 => "Commit fora de branch".to_owned(),
        1 => "1 arquivo guardado".to_owned(),
        files => format!("{files} arquivos guardados"),
    };
    let tags = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_child(widgets::tag(appearance, &kept, Tone::Neutral, false))
        .finish();
    column.add_child(padded(tags, 0., 3., 0.));
    match &panel.question {
        Some(Question::Discard(id)) if *id == saved.id => {
            column.add_child(padded(
                widgets::paragraph(
                    appearance,
                    "Apagar de vez as alterações guardadas desta cópia? Não dá para desfazer.",
                    11.,
                    Fill::Solid(AMBER_TEXT),
                ),
                0.,
                6.,
                0.,
            ));
            column.add_child(confirmation(
                panel,
                &saved.id,
                "Apagar de vez",
                CopiesAction::Discard(id.clone()),
                appearance,
            ));
        }
        Some(Question::Clean { .. } | Question::Discard(_)) | None => {
            let buttons = button_row()
                .with_child(widgets::button(
                    appearance,
                    None,
                    "Recuperar",
                    ButtonVariant::Outline,
                    panel.mouse("restore", &saved.id),
                    CopiesAction::Restore(saved.id.clone()),
                ))
                .with_child(widgets::button(
                    appearance,
                    None,
                    "Apagar…",
                    ButtonVariant::Naked,
                    panel.mouse("discard", &saved.id),
                    CopiesAction::AskDiscard(saved.id.clone()),
                ));
            column.add_child(padded(buttons.finish(), 0., 6., 0.));
        }
    }
    widgets::outlined_row(appearance, column.finish())
}

/// The branch and, on the right, when something last happened.
fn card_title(
    branch: Option<&str>,
    time: Option<String>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let name = widgets::strong(
        appearance,
        branch.unwrap_or("Fora de branch"),
        12.,
        theme.main_text_color(background),
    );
    let mut row = button_row().with_child(Expanded::new(1., name).finish());
    if let Some(time) = time {
        row.add_child(widgets::label(
            appearance,
            time,
            10.,
            theme.sub_text_color(background),
        ));
    }
    row.finish()
}

fn list_header(panel: &CopiesPanel, appearance: &Appearance) -> Box<dyn Element> {
    let title = widgets::overline(appearance, "No computador");
    let mut row = button_row().with_child(Expanded::new(1., title).finish());
    if !panel.working {
        row.add_child(widgets::button(
            appearance,
            Some(Icon::Plus),
            "Nova cópia",
            ButtonVariant::Primary,
            panel.mouse("header", "new"),
            CopiesAction::New,
        ));
    }
    row.finish()
}

/// What a copy needs before it runs, or `None` when it is ready.
fn lacks(files: &[String], packages: bool) -> Option<String> {
    let files = match files {
        [] => None,
        [file] => Some(format!("Falta {file}")),
        files => Some(format!("Faltam {} arquivos", files.len())),
    };
    match (files, packages) {
        (Some(files), true) => Some(format!("{files} e dependências")),
        (Some(files), false) => Some(files),
        (None, true) => Some("Faltam dependências".to_owned()),
        (None, false) => None,
    }
}

fn form_page(
    panel: &CopiesPanel,
    form: &Form,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let help = |text: String| widgets::paragraph(appearance, text, 11., muted);
    let place = match &form.folder {
        Some(folder) => format!("Pasta: {}", folder.display()),
        None => "A pasta recebe o nome da branch.".to_owned(),
    };
    let mut page = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(18.)
        .with_child(group(
            "Nome da branch",
            widgets::field(
                appearance,
                &panel.branch_input,
                panel.branch_input.is_focused(app),
            ),
            Some(help(place)),
            appearance,
        ))
        .with_child(group(
            "Começar de",
            segments(
                form.starts.iter().enumerate().map(|(index, start)| {
                    (
                        start.name.as_str(),
                        form.start == index,
                        CopiesAction::SetStart(index),
                    )
                }),
                "start",
                panel,
                appearance,
            ),
            Some(help(
                "O que está sem commit na pasta principal não vai junto.".to_owned(),
            )),
            appearance,
        ));
    if !form.files.is_empty() {
        let mut rows = check_rows();
        for (index, file) in form.files.iter().take(SHOWN_FILES).enumerate() {
            rows.add_child(check_row(
                panel,
                &file.path,
                (index == 0).then_some("Ignorado pelo Git, então a cópia nasce sem ele"),
                file.needed,
                CopiesAction::ToggleFile(index),
                appearance,
            ));
        }
        if let Some(rest) = rest_of_files(form.files.iter().map(|file| file.needed)) {
            rows.add_child(help(rest));
        }
        page.add_child(group(
            "Trazer da pasta principal",
            widgets::outlined_row(appearance, rows.finish()),
            Some(help(
                "Para fixar a lista no projeto, crie um arquivo .worktreeinclude.".to_owned(),
            )),
            appearance,
        ));
    }
    if let Some(install) = &form.install {
        let rows = check_rows().with_child(check_row(
            panel,
            install,
            Some("Roda no terminal da cópia, à vista"),
            form.installs,
            CopiesAction::ToggleInstall,
            appearance,
        ));
        page.add_child(group(
            "Dependências",
            widgets::outlined_row(appearance, rows.finish()),
            None,
            appearance,
        ));
    }
    page.add_child(group(
        "Depois, abrir",
        segments(
            [
                (
                    "Terminal",
                    !form.opens_claude,
                    CopiesAction::SetOpensClaude(false),
                ),
                (
                    "Claude",
                    form.opens_claude,
                    CopiesAction::SetOpensClaude(true),
                ),
            ]
            .into_iter(),
            "opens",
            panel,
            appearance,
        ),
        None,
        appearance,
    ));
    widgets::scrollable(
        appearance,
        panel.scroll.clone(),
        padded(page.finish(), 14., 12., 14.),
    )
}

/// Tells about the files that are not in the list by name.
fn rest_of_files(chosen: impl Iterator<Item = bool>) -> Option<String> {
    let hidden: Vec<bool> = chosen.skip(SHOWN_FILES).collect();
    let coming = hidden.iter().filter(|chosen| **chosen).count();
    match (coming, hidden.len() - coming) {
        (0, 0) => None,
        (0, others) => Some(format!("e mais {others} que ficam de fora")),
        (coming, 0) => Some(format!("e mais {coming} que vão junto")),
        (coming, others) => Some(format!(
            "e mais {coming} que vão junto e {others} que ficam de fora"
        )),
    }
}

fn form_footer(panel: &CopiesPanel, appearance: &Appearance) -> Box<dyn Element> {
    let mut buttons = button_row();
    if !panel.working {
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Criar cópia",
            ButtonVariant::Primary,
            panel.mouse("form", "create"),
            CopiesAction::Create,
        ));
        buttons.add_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("form", "cancel"),
            CopiesAction::CloseForm,
        ));
    }
    Container::new(padded(buttons.finish(), 14., 12., 12.))
        .with_border(Border::top(1.).with_border_fill(appearance.theme().outline()))
        .finish()
}

pub(super) fn group(
    title: &str,
    content: Box<dyn Element>,
    help: Option<Box<dyn Element>>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(6.)
        .with_child(widgets::strong(
            appearance,
            title,
            12.,
            theme.main_text_color(theme.surface_1()),
        ))
        .with_child(content);
    if let Some(help) = help {
        column.add_child(help);
    }
    column.finish()
}

fn segments<'a>(
    choices: impl Iterator<Item = (&'a str, bool, CopiesAction)>,
    kind: &'static str,
    panel: &CopiesPanel,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Min)
        .with_spacing(2.);
    for (text, on, action) in choices {
        row.add_child(widgets::segment(
            appearance,
            text,
            on,
            panel.mouse(kind, text),
            action,
        ));
    }
    let segments = Container::new(row.finish())
        .with_uniform_padding(2.)
        .with_background(theme.background())
        .with_border(Border::all(1.).with_border_fill(theme.outline()))
        .with_corner_radius(radius(6.))
        .finish();
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_child(segments)
        .finish()
}

fn check_rows() -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.)
}

fn check_row(
    panel: &CopiesPanel,
    name: &str,
    help: Option<&str>,
    on: bool,
    action: CopiesAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let mut texts = card_column().with_child(widgets::mono(
        appearance,
        name,
        11.,
        theme.main_text_color(background),
    ));
    if let Some(help) = help {
        texts.add_child(widgets::label(
            appearance,
            help,
            10.,
            theme.sub_text_color(background),
        ));
    }
    let row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Start)
        .with_spacing(8.)
        .with_child(widgets::check_box(on, appearance))
        .with_child(Expanded::new(1., texts.finish()).finish())
        .finish();
    Hoverable::new(panel.mouse("check", name), move |_| row)
        .with_cursor(Cursor::PointingHand)
        .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
        .finish()
}

fn confirmation(
    panel: &CopiesPanel,
    key: &str,
    text: &str,
    action: CopiesAction,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let buttons = button_row()
        .with_child(widgets::button(
            appearance,
            None,
            text,
            ButtonVariant::Danger,
            panel.mouse("confirm", key),
            action,
        ))
        .with_child(widgets::button(
            appearance,
            None,
            "Cancelar",
            ButtonVariant::Naked,
            panel.mouse("cancel", key),
            CopiesAction::Cancel,
        ));
    padded(buttons.finish(), 0., 6., 0.)
}

/// A copy with nothing of its own has nothing to compare.
fn can_compare(copy: &WorkingCopy) -> bool {
    !copy.main
        && !copy.missing
        && copy
            .state
            .as_ref()
            .is_ok_and(|state| state.changed > 0 || state.ahead != Some(0))
}

fn can_clean(project: Option<&Path>, copy: &WorkingCopy, has_terminal: bool) -> bool {
    !copy.main
        && !copy.missing
        && copy.locked.is_none()
        && !has_terminal
        && !project.is_some_and(|project| kikito_copies::is_inside(project, &copy.folder))
}

fn tags_of(copy: &WorkingCopy, base: Option<&str>, has_terminal: bool) -> Vec<(String, Tone)> {
    let mut tags = Vec::new();
    if copy.main {
        tags.push(("Principal".to_owned(), Tone::Neutral));
    }
    if copy.missing {
        tags.push(("Pasta não encontrada".to_owned(), Tone::Danger));
    } else if let Ok(state) = &copy.state {
        tags.push(match state.changed {
            0 => ("Tudo em commit".to_owned(), Tone::Ok),
            1 => ("1 arquivo sem commit".to_owned(), Tone::Warn),
            changed => (format!("{changed} arquivos sem commit"), Tone::Warn),
        });
        if let (Some(base), Some(ahead)) = (base, state.ahead)
            && copy.branch.as_deref() != Some(base)
        {
            tags.push(match ahead {
                0 => (format!("Nada fora de {base}"), Tone::Ok),
                1 => (format!("1 commit fora de {base}"), Tone::Neutral),
                ahead => (format!("{ahead} commits fora de {base}"), Tone::Neutral),
            });
        }
    }
    if has_terminal {
        tags.push(("Terminal aberto".to_owned(), Tone::Neutral));
    }
    match copy.locked.as_deref() {
        Some("") => tags.push(("Travada".to_owned(), Tone::Warn)),
        Some(reason) => tags.push((format!("Travada: {reason}"), Tone::Warn)),
        None => {}
    }
    tags
}

fn clean_question(inspection: &Inspection) -> String {
    let kept = match inspection.changed {
        0 => String::new(),
        1 => " O arquivo sem commit fica guardado e pode voltar.".to_owned(),
        changed => format!(" Os {changed} arquivos sem commit ficam guardados e podem voltar."),
    };
    format!("Apagar a pasta desta cópia? A branch continua no projeto.{kept}")
}

fn lost_warning(lost: &[String]) -> String {
    format!(
        "O Git ignora estes itens, então eles não são guardados e somem de vez: {}. Copie antes o \
         que quiser manter.",
        listed_names(lost)
    )
}

pub(super) fn listed_names(files: &[String]) -> String {
    let names = files
        .iter()
        .take(SHOWN_NAMES)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    match files.len().saturating_sub(SHOWN_NAMES) {
        0 => names,
        more => format!("{names} e mais {more}"),
    }
}

fn card_column() -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(3.)
}

pub(super) fn button_row() -> Flex {
    Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(6.)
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

fn header(panel: &CopiesPanel, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let title = match (&panel.form, &panel.comparison) {
        (Some(_), _) => "Nova cópia".to_owned(),
        (None, Some(comparison)) => compare_render::title(comparison),
        (None, None) => "Cópias do projeto".to_owned(),
    };
    let title = widgets::strong(appearance, title, 13., theme.main_text_color(background));
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::GitBranch,
            theme.sub_text_color(background),
            14.,
        ))
        .with_child(Expanded::new(1., title).finish());
    if panel.working {
        row.add_child(widgets::label(
            appearance,
            "Trabalhando…",
            11.,
            theme.sub_text_color(background),
        ));
    }
    if panel.form.is_none() {
        row.add_child(widgets::icon_button(
            appearance,
            Icon::Refresh,
            panel.mouse("header", "refresh"),
            CopiesAction::Refresh,
            Some("Atualizar"),
            false,
        ));
    }
    let row = row
        .with_child(widgets::icon_button(
            appearance,
            Icon::X,
            panel.mouse("header", "close"),
            CopiesAction::Close,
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

/// The end of the path, which is what tells copies apart; the start is the same for all of them.
fn short_path(folder: &Path) -> String {
    let path = folder.to_string_lossy().replace('\\', "/");
    let parts: Vec<&str> = path.split('/').collect();
    match parts.len().checked_sub(3) {
        Some(skipped) if skipped > 0 => format!("…/{}", parts[skipped..].join("/")),
        _ => path,
    }
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
