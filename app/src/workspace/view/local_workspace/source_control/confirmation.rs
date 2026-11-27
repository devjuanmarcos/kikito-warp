use warpui::elements::{DispatchEventResult, Element, EventHandler};
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::UiComponent;

use crate::appearance::Appearance;
use crate::ui_components::dialog::{Dialog, dialog_styles};
use crate::workspace::action::WorkspaceAction;
use crate::workspace::view::local_workspace::ws_style::mouse_state;

pub(crate) fn discard_dialog(
    path: Option<(&str, bool)>,
    all: bool,
    pending: bool,
    appearance: &Appearance,
) -> Option<Box<dyn Element>> {
    let (title, body, confirm, cancel) = match path {
        Some((path, untracked)) => (
            format!("Descartar alterações em \"{path}\"?"),
            if untracked {
                "O arquivo não rastreado será movido para a Lixeira e poderá ser restaurado."
            } else {
                "As alterações não preparadas serão perdidas. As alterações preparadas serão mantidas."
            },
            WorkspaceAction::ConfirmDiscardLocalGitPath,
            WorkspaceAction::CancelDiscardLocalGitPath,
        ),
        None if all => (
            "Descartar todas as alterações?".to_owned(),
            "As alterações não preparadas serão perdidas e os arquivos não rastreados serão movidos para a Lixeira. As alterações preparadas serão mantidas.",
            WorkspaceAction::ConfirmLocalGitAction,
            WorkspaceAction::CancelLocalGitConfirmation,
        ),
        None => return None,
    };
    let cancel_button_action = cancel.clone();
    let cancel_button = appearance
        .ui_builder()
        .button(ButtonVariant::Basic, mouse_state("git-modal-cancel", 0))
        .with_centered_text_label("Cancelar".into())
        .build()
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(cancel_button_action.clone());
        })
        .finish();
    let mut dialog = Dialog::new(title, Some(body.to_owned()), dialog_styles(appearance))
        .with_width(480.)
        .with_bottom_row_child(cancel_button);
    if !pending {
        dialog = dialog.with_bottom_row_child(
            appearance
                .ui_builder()
                .button(ButtonVariant::Accent, mouse_state("git-modal-confirm", 0))
                .with_centered_text_label("Descartar alterações".into())
                .build()
                .on_click(move |ctx, _, _| {
                    ctx.dispatch_typed_action(confirm.clone());
                })
                .finish(),
        );
    }
    let cancel_on_dismiss = cancel.clone();
    let dialog = dialog
        .build()
        .prevent_interaction_with_other_elements()
        .on_dismiss(move |ctx, _| {
            ctx.dispatch_typed_action(cancel_on_dismiss.clone());
        })
        .finish();
    Some(
        EventHandler::new(dialog)
            .with_always_handle()
            .on_keydown(move |ctx, _, keystroke| {
                if keystroke.key.eq_ignore_ascii_case("escape") {
                    ctx.dispatch_typed_action(cancel.clone());
                }
                DispatchEventResult::StopPropagation
            })
            .finish(),
    )
}
