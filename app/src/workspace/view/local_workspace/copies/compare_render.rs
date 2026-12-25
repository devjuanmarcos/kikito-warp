use chrono::Local;
use kikito_copies::{Comparison, FileChange};
use warp_core::ui::Icon;
use warp_core::ui::theme::Fill;
use warpui::AppContext;
use warpui::elements::{
    Border, ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex, Hoverable,
    MainAxisSize, ParentElement, Wrap,
};
use warpui::platform::Cursor;

use super::super::archive::when;
use super::super::panel_widgets::{
    self as widgets, AMBER_TEXT, ButtonVariant, GREEN_TEXT, RED_TEXT, Tone,
};
use super::super::ws_style::{fg_overlay, radius};
use super::render::{button_row, group, listed_names, padded};
use super::{CopiesAction, CopiesPanel};
use crate::appearance::Appearance;

const SHOWN_CHANGES: usize = 200;
const SHOWN_COMMITS: usize = 30;
const LETTER_WIDTH: f32 = 10.;

/// What the bottom of the page offers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Resolve,
    Nothing,
    Commit,
    BringTarget,
    Join,
}

fn step(comparison: &Comparison) -> Step {
    let conflicts = comparison
        .conflicts
        .as_ref()
        .is_some_and(|conflicts| !conflicts.is_empty());
    if comparison.unresolved.is_some() {
        Step::Resolve
    } else if comparison.uncommitted > 0 {
        Step::Commit
    } else if comparison.commits.is_empty() {
        Step::Nothing
    } else if conflicts {
        Step::BringTarget
    } else {
        Step::Join
    }
}

pub(super) fn title(comparison: &Comparison) -> String {
    format!(
        "{} e {}",
        comparison.branch.as_deref().unwrap_or("Fora de branch"),
        target(comparison)
    )
}

fn target(comparison: &Comparison) -> &str {
    comparison.target.as_deref().unwrap_or("pasta principal")
}

pub(super) fn page(
    panel: &CopiesPanel,
    comparison: &Comparison,
    appearance: &Appearance,
    app: &AppContext,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let mut page = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(16.);
    let tags = tags(comparison);
    if !tags.is_empty() {
        let mut row = Wrap::row().with_spacing(4.).with_run_spacing(4.);
        for (text, tone) in tags {
            row.add_child(widgets::tag(appearance, &text, tone, false));
        }
        page.add_child(row.finish());
    }
    if !comparison.files.is_empty() {
        let mut rows = rows();
        for file in comparison.files.iter().take(SHOWN_CHANGES) {
            rows.add_child(file_row(panel, file, appearance));
        }
        let hidden = comparison.files.len().saturating_sub(SHOWN_CHANGES);
        let help = if hidden > 0 {
            format!(
                "Clique num arquivo para ver as diferenças numa aba. Mais {hidden} fora da lista."
            )
        } else {
            "Clique num arquivo para ver as diferenças numa aba.".to_owned()
        };
        page.add_child(group(
            "O que muda",
            framed(rows, appearance),
            Some(widgets::paragraph(appearance, help, 11., muted)),
            appearance,
        ));
    }
    if !comparison.commits.is_empty() {
        let today = Local::now().date_naive();
        let mut rows = rows();
        for commit in comparison.commits.iter().take(SHOWN_COMMITS) {
            let subject = widgets::label(
                appearance,
                commit.subject.clone(),
                11.,
                theme.main_text_color(theme.surface_1()),
            );
            let row = button_row()
                .with_child(Expanded::new(1., subject).finish())
                .with_child(widgets::label(
                    appearance,
                    when(commit.time, today),
                    10.,
                    muted,
                ));
            rows.add_child(padded(row.finish(), 10., 5., 5.));
        }
        let hidden = comparison.commits.len().saturating_sub(SHOWN_COMMITS);
        page.add_child(group(
            "Commits que só esta cópia tem",
            framed(rows, appearance),
            (hidden > 0).then(|| {
                widgets::paragraph(
                    appearance,
                    format!("e mais {hidden} antes destes"),
                    11.,
                    muted,
                )
            }),
            appearance,
        ));
    }
    match step(comparison) {
        Step::Commit => {
            let mut content = Flex::column()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
                .with_spacing(6.)
                .with_child(widgets::field(
                    appearance,
                    &panel.message_input,
                    panel.message_input.is_focused(app),
                ));
            if !panel.working {
                let text = match comparison.uncommitted {
                    1 => "Fazer commit de 1 arquivo".to_owned(),
                    files => format!("Fazer commit de {files} arquivos"),
                };
                content.add_child(
                    button_row()
                        .with_child(widgets::button(
                            appearance,
                            None,
                            &text,
                            ButtonVariant::Primary,
                            panel.mouse("compare", "commit"),
                            CopiesAction::Commit,
                        ))
                        .finish(),
                );
            }
            page.add_child(group(
                "Guardar o que falta",
                content.finish(),
                None,
                appearance,
            ));
        }
        Step::Nothing => page.add_child(widgets::paragraph(
            appearance,
            format!(
                "Esta cópia não tem nada diferente de {}.",
                target(comparison)
            ),
            11.,
            muted,
        )),
        Step::Resolve | Step::BringTarget | Step::Join => {}
    }
    widgets::scrollable(
        appearance,
        panel.scroll.clone(),
        padded(page.finish(), 14., 12., 14.),
    )
}

pub(super) fn footer(
    panel: &CopiesPanel,
    comparison: &Comparison,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let muted = theme.sub_text_color(theme.surface_1());
    let target = target(comparison);
    let step = step(comparison);
    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.);
    if let Some(files) = comparison
        .unresolved
        .as_ref()
        .filter(|files| !files.is_empty())
    {
        column.add_child(widgets::paragraph(
            appearance,
            format!("Falta resolver: {}.", listed_names(files)),
            11.,
            Fill::Solid(AMBER_TEXT),
        ));
    }
    let (help, main_action) = match step {
        Step::Resolve => (
            Some("Concluir só aceita arquivos sem as marcas de conflito.".to_owned()),
            Some(("Concluir".to_owned(), CopiesAction::FinishMerge)),
        ),
        Step::Nothing => (None, None),
        Step::Commit => (
            Some(format!("Faça commit do que falta para juntar em {target}.")),
            None,
        ),
        Step::BringTarget => (
            Some(
                "Os mesmos trechos mudaram nos dois lados. Resolva na cópia e depois junte."
                    .to_owned(),
            ),
            Some((
                format!("Trazer {target} para a cópia"),
                CopiesAction::BringTarget,
            )),
        ),
        Step::Join if comparison.target.is_none() => (
            Some("Abra uma branch na pasta principal para poder juntar.".to_owned()),
            None,
        ),
        Step::Join => (
            Some(
                "A junção acontece na pasta principal. Nada é enviado para o servidor.".to_owned(),
            ),
            Some((format!("Juntar em {target}"), CopiesAction::Join)),
        ),
    };
    if let Some(help) = help {
        column.add_child(widgets::paragraph(appearance, help, 11., muted));
    }
    let mut buttons = button_row();
    if !panel.working {
        if let Some((text, action)) = main_action {
            buttons.add_child(widgets::button(
                appearance,
                None,
                &text,
                ButtonVariant::Primary,
                panel.mouse("compare", "main"),
                action,
            ));
        }
        if step == Step::Resolve {
            buttons.add_child(widgets::button(
                appearance,
                Some(Icon::Terminal),
                "Abrir terminal",
                ButtonVariant::Outline,
                panel.mouse("compare", "terminal"),
                CopiesAction::OpenTerminal(comparison.folder.clone()),
            ));
            buttons.add_child(widgets::button(
                appearance,
                None,
                "Desistir",
                ButtonVariant::Naked,
                panel.mouse("compare", "abort"),
                CopiesAction::AbortMerge,
            ));
        }
    }
    buttons.add_child(widgets::button(
        appearance,
        None,
        "Voltar",
        ButtonVariant::Naked,
        panel.mouse("compare", "back"),
        CopiesAction::CloseComparison,
    ));
    column.add_child(buttons.finish());
    Container::new(padded(column.finish(), 14., 12., 12.))
        .with_border(Border::top(1.).with_border_fill(theme.outline()))
        .finish()
}

fn tags(comparison: &Comparison) -> Vec<(String, Tone)> {
    let mut tags = Vec::new();
    match comparison.files.len() {
        0 => {}
        1 => tags.push(("1 arquivo".to_owned(), Tone::Neutral)),
        files => tags.push((format!("{files} arquivos"), Tone::Neutral)),
    }
    match comparison.commits.len() {
        0 => {}
        1 => tags.push(("1 commit".to_owned(), Tone::Neutral)),
        commits => tags.push((format!("{commits} commits"), Tone::Neutral)),
    }
    if comparison.unresolved.is_some() {
        tags.push(("Juntando a principal".to_owned(), Tone::Warn));
        return tags;
    }
    match comparison.uncommitted {
        0 => {}
        1 => tags.push(("1 arquivo sem commit".to_owned(), Tone::Warn)),
        files => tags.push((format!("{files} arquivos sem commit"), Tone::Warn)),
    }
    match comparison.conflicts.as_deref() {
        Some([]) if !tags.is_empty() => {
            tags.push(("Junta sem conflito".to_owned(), Tone::Ok));
        }
        Some([]) | None => {}
        Some([_]) => tags.push(("1 arquivo com conflito".to_owned(), Tone::Warn)),
        Some(files) => tags.push((format!("{} arquivos com conflito", files.len()), Tone::Warn)),
    }
    tags
}

fn file_row(panel: &CopiesPanel, file: &FileChange, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let muted = theme.sub_text_color(background);
    let color = match file.status {
        'A' => Fill::Solid(GREEN_TEXT),
        'D' => Fill::Solid(RED_TEXT),
        'M' | 'T' => Fill::Solid(AMBER_TEXT),
        _ => muted,
    };
    let letter = widgets::mono(appearance, file.status.to_string(), 11., color);
    let name = widgets::mono(
        appearance,
        file.path.clone(),
        11.,
        theme.main_text_color(background),
    );
    let mut row = button_row()
        .with_child(
            ConstrainedBox::new(letter)
                .with_width(LETTER_WIDTH)
                .finish(),
        )
        .with_child(Expanded::new(1., name).finish());
    if file.uncommitted {
        row.add_child(widgets::label(
            appearance,
            "sem commit",
            10.,
            Fill::Solid(AMBER_TEXT),
        ));
    }
    match file.lines {
        Some((added, removed)) => {
            for (text, color) in [
                (format!("+{added}"), GREEN_TEXT),
                (format!("−{removed}"), RED_TEXT),
            ] {
                row.add_child(widgets::mono(appearance, text, 10., Fill::Solid(color)));
            }
        }
        None => row.add_child(widgets::label(appearance, "binário", 10., muted)),
    }
    let row = padded(row.finish(), 10., 5., 5.);
    let hover = fg_overlay(theme, 10);
    let action = CopiesAction::OpenChanges(file.path.clone());
    Hoverable::new(panel.mouse("change", &file.path), move |mouse| {
        let row = Container::new(row);
        if mouse.is_mouse_over_element() {
            row.with_background(hover).finish()
        } else {
            row.finish()
        }
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| ctx.dispatch_typed_action(action.clone()))
    .finish()
}

fn rows() -> Flex {
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
}

fn framed(rows: Flex, appearance: &Appearance) -> Box<dyn Element> {
    Container::new(rows.finish())
        .with_padding_top(4.)
        .with_padding_bottom(4.)
        .with_border(Border::all(1.).with_border_fill(appearance.theme().outline()))
        .with_corner_radius(radius(6.))
        .finish()
}

#[cfg(test)]
#[path = "compare_render_tests.rs"]
mod tests;
