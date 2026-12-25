use pathfinder_color::ColorU;
use warp_core::ui::Icon;
use warpui::elements::{
    Border, Container, CrossAxisAlignment, Element, Flex, Hoverable, MainAxisSize, ParentElement,
    Text, Wrap,
};
use warpui::platform::Cursor;
use warpui::text_layout::ClipConfig;

use super::super::ws_style::{mouse_state, radius, sized_icon};
use super::changes::small_secondary_button;
use crate::appearance::Appearance;
use crate::local_git::{ConflictBlock, ConflictChoice, FileConflict};
use crate::workspace::action::WorkspaceAction;

const INDENT: f32 = 26.;
const SHOWN_LINES: usize = 8;

/// Tells how much of the file is left to resolve and opens its blocks.
pub(super) fn toggle(
    conflict: &FileConflict,
    open: bool,
    key: i64,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let color = theme.sub_text_color(theme.surface_1());
    let path = conflict.path.clone();
    let label = summary(conflict);
    Hoverable::new(mouse_state("git-conflict-open", key), move |_| {
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(3.)
            .with_child(sized_icon(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                color,
                11.,
            ))
            .with_child(
                Text::new_inline(label, appearance.ui_font_family(), 11.)
                    .with_color(color.into())
                    .finish(),
            )
            .finish()
    })
    .with_cursor(Cursor::PointingHand)
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(WorkspaceAction::ToggleLocalGitConflictFile(path.clone()))
    })
    .finish()
}

pub(super) fn summary(conflict: &FileConflict) -> String {
    match conflict.blocks.as_deref() {
        None => "arquivo inteiro".to_owned(),
        Some([]) => "resolvido".to_owned(),
        Some([_]) => "1 bloco".to_owned(),
        Some(blocks) => format!("{} blocos", blocks.len()),
    }
}

/// The open file's blocks, each with both sides and the choices.
pub(super) fn render(
    conflict: &FileConflict,
    operation_pending: bool,
    key: i64,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut content = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(8.);
    match conflict.blocks.as_deref() {
        None => {
            let whole = |theirs| WorkspaceAction::ResolveLocalGitConflict {
                path: conflict.path.clone(),
                theirs,
            };
            content.add_child(buttons(
                vec![
                    (Icon::ArrowLeft, "Usar atual", whole(false)),
                    (Icon::ArrowRight, "Usar recebida", whole(true)),
                ],
                operation_pending,
                key,
                appearance,
            ));
        }
        Some([]) => {
            content.add_child(small_text(
                "Sem conflitos no arquivo.".to_owned(),
                appearance,
            ));
            content.add_child(buttons(
                vec![(
                    Icon::Check,
                    "Marcar como resolvido",
                    WorkspaceAction::StageLocalGitPath(conflict.path.clone()),
                )],
                operation_pending,
                key,
                appearance,
            ));
        }
        Some(blocks) => {
            for (index, block) in blocks.iter().enumerate() {
                content.add_child(block_card(
                    &conflict.path,
                    index,
                    block,
                    operation_pending,
                    key,
                    appearance,
                ));
            }
        }
    }
    Container::new(content.finish())
        .with_padding_left(INDENT)
        .with_padding_right(14.)
        .with_padding_top(2.)
        .with_padding_bottom(8.)
        .finish()
}

fn block_card(
    path: &str,
    index: usize,
    block: &ConflictBlock,
    operation_pending: bool,
    key: i64,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let colors = &theme.terminal_colors().normal;
    let choose = |choice| WorkspaceAction::ResolveLocalGitConflictBlock {
        path: path.to_owned(),
        block: Box::new(block.clone()),
        choice,
    };
    Container::new(
        Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_spacing(6.)
            .with_child(small_text(
                format!("Bloco {} · linha {}", index + 1, block.line),
                appearance,
            ))
            .with_child(side(
                format!("Atual · {}", block.ours_name),
                &block.ours,
                colors.green.into(),
                appearance,
            ))
            .with_child(side(
                format!("Recebida · {}", block.theirs_name),
                &block.theirs,
                colors.blue.into(),
                appearance,
            ))
            .with_child(buttons(
                vec![
                    (Icon::ArrowLeft, "Usar atual", choose(ConflictChoice::Ours)),
                    (
                        Icon::ArrowRight,
                        "Usar recebida",
                        choose(ConflictChoice::Theirs),
                    ),
                    (Icon::Plus, "Usar as duas", choose(ConflictChoice::Both)),
                ],
                operation_pending,
                key.wrapping_add((index as i64 + 1) * 8),
                appearance,
            ))
            .finish(),
    )
    .with_uniform_padding(8.)
    .with_border(Border::all(1.).with_border_fill(theme.outline()))
    .with_corner_radius(radius(6.))
    .finish()
}

fn side(name: String, text: &str, color: ColorU, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let lines = shown(text);
    let mut code = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch);
    for line in lines {
        code.add_child(
            Text::new_inline(line, appearance.monospace_font_family(), 11.)
                .with_color(theme.main_text_color(theme.background()).into())
                .soft_wrap(false)
                .with_clip(ClipConfig::ellipsis())
                .finish(),
        );
    }
    Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_spacing(3.)
        .with_child(small_text(name, appearance))
        .with_child(
            Container::new(code.finish())
                .with_background(theme.background())
                .with_border(Border::left(2.).with_border_color(color))
                .with_padding_left(8.)
                .with_padding_right(8.)
                .with_padding_top(5.)
                .with_padding_bottom(5.)
                .finish(),
        )
        .finish()
}

/// The first lines, ready for one-line texts; an empty side is one the other branch deleted.
pub(super) fn shown(text: &str) -> Vec<String> {
    if text.is_empty() {
        return vec!["(apagou este trecho)".to_owned()];
    }
    let total = text.lines().count();
    let mut lines: Vec<String> = text
        .lines()
        .take(SHOWN_LINES)
        .map(|line| match line.replace('\t', "    ") {
            empty if empty.is_empty() => " ".to_owned(),
            line => line,
        })
        .collect();
    match total.saturating_sub(SHOWN_LINES) {
        0 => {}
        1 => lines.push("… mais 1 linha".to_owned()),
        more => lines.push(format!("… mais {more} linhas")),
    }
    lines
}

fn small_text(text: String, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Text::new_inline(text, appearance.ui_font_family(), 11.)
        .with_color(theme.sub_text_color(theme.surface_1()).into())
        .soft_wrap(false)
        .with_clip(ClipConfig::ellipsis())
        .finish()
}

fn buttons(
    choices: Vec<(Icon, &'static str, WorkspaceAction)>,
    operation_pending: bool,
    key: i64,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let mut row = Wrap::row().with_spacing(6.).with_run_spacing(6.);
    if !operation_pending {
        for (index, (icon, label, action)) in choices.into_iter().enumerate() {
            row.add_child(small_secondary_button(
                icon,
                label,
                action,
                ("git-conflict-choice", key.wrapping_add(index as i64)),
                appearance,
            ));
        }
    }
    row.finish()
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
