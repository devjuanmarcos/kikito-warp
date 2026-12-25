use super::super::model::RequestRef;
use super::*;

fn items(entries: &[MenuEntry]) -> Vec<&MenuItem> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Item(item) => Some(item),
            MenuEntry::Header(_) | MenuEntry::Note(_) | MenuEntry::Separator => None,
        })
        .collect()
}

#[test]
fn saved_request_menu_opens_the_request_before_acting_on_it() {
    let reference = RequestRef::new("clientes", "criar");
    let open = ApiClientAction::SelectRequest(reference.clone());
    let entries = request_menu(true, in_request(&reference.key(), open.clone()));
    let items = items(&entries);
    let last = items.last().unwrap();

    assert_eq!(
        items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        ["Copiar como cURL", "Duplicar", "Excluir…"]
    );
    assert!(last.danger);
    assert_eq!(
        last.action,
        Some(ApiClientAction::OpenThen {
            key: reference.key(),
            open: Box::new(open),
            then: Box::new(ApiClientAction::RequestDelete),
        })
    );
}

#[test]
fn draft_menu_discards_instead_of_deleting() {
    let entries = request_menu(false, |action| action);
    let last = items(&entries).pop().unwrap();
    assert_eq!(last.label, "Descartar rascunho");
    assert_eq!(last.action, Some(ApiClientAction::ConfirmDelete));
}

#[test]
fn folder_menu_creates_inside_the_folder_and_names_the_toggle_by_state() {
    let open = folder_menu("clientes", false);
    let collapsed = folder_menu("clientes", true);
    assert_eq!(
        items(&open)[0].action,
        Some(ApiClientAction::NewRequest("clientes".to_owned()))
    );
    assert_eq!(items(&open)[1].label, "Recolher");
    assert_eq!(items(&collapsed)[1].label, "Expandir");
}
