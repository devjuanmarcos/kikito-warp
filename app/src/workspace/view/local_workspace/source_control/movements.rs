use warp_core::ui::Icon;
use warpui::elements::{
    ConstrainedBox, Container, CrossAxisAlignment, Element, Expanded, Flex, Hoverable,
    MainAxisSize, ParentElement, Text,
};
use warpui::text_layout::ClipConfig;

use super::super::home::relative_time;
use super::super::ws_style::{fg_overlay, mouse_state, sized_icon};
use super::changes::{head_name, section_header, small_secondary_button};
use super::extras::confirmation_row;
use super::{GitConfirmation, GitPanelSection, SourceControl};
use crate::appearance::Appearance;
use crate::local_git::{BranchMovement, HeadState};
use crate::workspace::action::WorkspaceAction;

const ROW_HEIGHT: f32 = 26.;

/// What moved the current branch, each row with a way back to before it.
pub(super) fn render(
    source_control: &SourceControl<'_>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let open = source_control.panel.movements_open;
    let mut section = Flex::column()
        .with_main_axis_size(MainAxisSize::Min)
        .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
        .with_child(section_header(
            "MOVIMENTOS DA BRANCH",
            GitPanelSection::Movements,
            !open,
            Flex::row().finish(),
            appearance,
        ));
    let Some(status) = source_control.status.filter(|_| open) else {
        return section.finish();
    };
    if let Some(confirmation @ GitConfirmation::GoBack { .. }) = source_control.confirmation {
        section.add_child(confirmation_row(
            confirmation,
            source_control.operation_pending,
            appearance,
        ));
    }
    let empty = match &status.head {
        HeadState::Detached => Some("Abra uma branch para ver os movimentos dela."),
        HeadState::Branch(_) | HeadState::Unborn if source_control.movements.is_empty() => {
            Some("Nenhum movimento para desfazer.")
        }
        HeadState::Branch(_) | HeadState::Unborn => None,
    };
    if let Some(text) = empty {
        section.add_child(hint(text, appearance));
        return section.finish();
    }
    let can_go_back = !source_control.operation_pending && source_control.merging.is_none();
    for (index, movement) in source_control.movements.iter().enumerate() {
        let go_back =
            status
                .head_oid
                .clone()
                .filter(|_| can_go_back)
                .map(|head| GitConfirmation::GoBack {
                    branch: head_name(status).to_owned(),
                    head,
                    before: movement.before.clone(),
                    movement: format!("{} {}", movement.kind, movement.detail)
                        .trim_end()
                        .to_owned(),
                    later: index,
                });
        section.add_child(row(index, movement, go_back, appearance));
    }
    Container::new(section.finish())
        .with_padding_bottom(6.)
        .finish()
}

pub(super) fn question(branch: &str, before: &str, movement: &str, later: usize) -> String {
    let together = match later {
        0 => String::new(),
        1 => " Isso desfaz também o movimento que veio depois.".to_owned(),
        later => format!(" Isso desfaz também os {later} movimentos que vieram depois."),
    };
    let before: String = before.chars().take(7).collect();
    format!(
        "Voltar {branch} para {before}, antes de \"{movement}\"?{together} O que está sem commit \
         fica como está, e o que já foi enviado continua no servidor."
    )
}

fn hint(text: &'static str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    Container::new(
        Text::new_inline(text, appearance.ui_font_family(), 12.)
            .with_color(theme.hint_text_color(theme.surface_1()).into())
            .finish(),
    )
    .with_padding_left(14.)
    .with_padding_top(4.)
    .with_padding_bottom(8.)
    .finish()
}

fn row(
    index: usize,
    movement: &BranchMovement,
    go_back: Option<GitConfirmation>,
    appearance: &Appearance,
) -> Box<dyn Element> {
    let theme = appearance.theme();
    let background = theme.surface_1();
    let state = mouse_state("git-movement-row", index as i64);
    let hovered = state.lock().unwrap().is_mouse_over_element();
    let text = |value: String, size: f32| {
        Text::new_inline(value, appearance.ui_font_family(), size)
            .soft_wrap(false)
            .with_clip(ClipConfig::ellipsis())
    };
    let mut row = Flex::row()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(8.)
        .with_child(sized_icon(
            Icon::GitCommit,
            theme.sub_text_color(background),
            12.,
        ))
        .with_child(
            text(movement.kind.to_owned(), 12.)
                .with_color(theme.main_text_color(background).into())
                .finish(),
        )
        .with_child(
            Expanded::new(
                1.,
                text(movement.detail.clone(), 11.)
                    .with_color(theme.sub_text_color(background).into())
                    .finish(),
            )
            .finish(),
        );
    match go_back {
        Some(go_back) if hovered => row.add_child(small_secondary_button(
            Icon::ReverseLeft,
            "Voltar para antes",
            WorkspaceAction::RequestLocalGitConfirmation(go_back),
            ("git-movement-back", index as i64),
            appearance,
        )),
        Some(_) | None => row.add_child(
            text(relative_time(movement.time_ms), 10.)
                .with_color(theme.hint_text_color(background).into())
                .finish(),
        ),
    }
    Hoverable::new(state, move |mouse| {
        let mut container = Container::new(row.finish())
            .with_padding_left(14.)
            .with_padding_right(8.);
        if mouse.is_mouse_over_element() {
            container = container.with_background(fg_overlay(theme, 5));
        }
        ConstrainedBox::new(container.finish())
            .with_height(ROW_HEIGHT)
            .finish()
    })
    .with_defer_events_to_children()
    .finish()
}

#[cfg(test)]
#[path = "movements_tests.rs"]
mod tests;
