use std::collections::HashMap;

use warpui::keymap::{ContextPredicate, Keystroke};

use super::*;

fn binding(name: &str, description: &str, trigger: Option<&str>) -> CommandBinding {
    let mut binding = CommandBinding::placeholder(description.to_owned());
    binding.name = name.to_owned();
    binding.trigger = trigger.map(|keys| Keystroke::parse(keys).unwrap());
    binding
}

#[test]
fn categorizes_bindings_by_scope_and_action() {
    let cases = [
        (
            "project_buttons:create_new_project",
            KeybindingCategory::Kikito,
        ),
        (
            "workspace:add_current_dir_as_project",
            KeybindingCategory::Kikito,
        ),
        (
            "workspace:toggle_local_workspace_tabs_in_sidebar",
            KeybindingCategory::Kikito,
        ),
        ("workspace:open_local_browser", KeybindingCategory::Kikito),
        ("workspace:go_to_project", KeybindingCategory::Kikito),
        ("browser:focus_address_bar", KeybindingCategory::Browser),
        (
            "workspace:toggle_maximize_code_review_panel",
            KeybindingCategory::VersionControl,
        ),
        ("workspace:git_commit", KeybindingCategory::VersionControl),
        ("workspace:new_tab", KeybindingCategory::TabsAndPanes),
        (
            "workspace:activate_next_tab",
            KeybindingCategory::TabsAndPanes,
        ),
        ("pane_group:split_right", KeybindingCategory::TabsAndPanes),
        (
            "app:reopen_closed_session",
            KeybindingCategory::TabsAndPanes,
        ),
        ("terminal:clear_buffer", KeybindingCategory::Terminal),
        ("input:clear_line", KeybindingCategory::Terminal),
        ("find:next", KeybindingCategory::Terminal),
        ("editor_view:select_all", KeybindingCategory::Editor),
        ("code_editor:save", KeybindingCategory::Editor),
        ("file_tree:rename", KeybindingCategory::Editor),
        (
            "workspace:toggle_command_palette",
            KeybindingCategory::General,
        ),
        ("workspace:increase_font_size", KeybindingCategory::General),
    ];
    for (name, expected) in cases {
        assert_eq!(keybinding_category(name, None), expected, "{name}");
    }
}

#[test]
fn terminal_binding_group_is_a_fallback() {
    assert_eq!(
        keybinding_category("notebookview:run", Some(BindingGroup::Terminal)),
        KeybindingCategory::Terminal
    );
    assert_eq!(
        keybinding_category("notebookview:run", None),
        KeybindingCategory::General
    );
}

#[test]
fn group_and_chip_orders_cover_every_category() {
    for order in [
        KeybindingCategory::GROUP_ORDER,
        KeybindingCategory::CHIP_ORDER,
    ] {
        assert_eq!(order.iter().unique().count(), order.len());
    }
    assert_eq!(KeybindingCategory::CHIP_ORDER[0].label(), "Kikito");
    assert_eq!(KeybindingCategory::TabsAndPanes.label(), "Abas e painéis");
    assert_eq!(
        KeybindingCategory::VersionControl.label(),
        "Controle de versão"
    );
}

#[test]
fn only_plain_escape_cancels_recording() {
    assert!(is_cancel_keystroke(&Keystroke::parse("escape").unwrap()));
    assert!(!is_cancel_keystroke(
        &Keystroke::parse("shift-escape").unwrap()
    ));
    assert!(!is_cancel_keystroke(&Keystroke::parse("ctrl-e").unwrap()));
}

#[test]
fn modified_compares_with_default_trigger() {
    let defaults = HashMap::from([
        ("a:x".to_owned(), Some(Keystroke::parse("ctrl-x").unwrap())),
        ("a:y".to_owned(), None),
    ]);
    assert!(!is_modified(
        &binding("a:x", "X", Some("ctrl-x")),
        &defaults
    ));
    assert!(is_modified(
        &binding("a:x", "X", Some("ctrl-shift-X")),
        &defaults
    ));
    assert!(is_modified(&binding("a:x", "X", None), &defaults));
    assert!(is_modified(&binding("a:y", "Y", Some("ctrl-y")), &defaults));
    assert!(!is_modified(
        &binding("a:unknown", "?", Some("ctrl-u")),
        &defaults
    ));
}

#[test]
fn conflicts_ignore_bindings_sharing_a_name_or_description() {
    let bindings = vec![
        binding("a:marker", "Marcador", Some("ctrl-shift-B")),
        binding("a:panel", "Painel", Some("ctrl-shift-B")),
        binding("a:find", "Buscar no bloco", Some("ctrl-f")),
        binding("a:find", "Buscar no terminal", Some("ctrl-f")),
        binding("a:repo", "Abrir repositório", Some("alt-shift-O")),
        binding("b:repo", "Abrir repositório", Some("alt-shift-O")),
        binding("a:none", "Sem tecla", None),
    ];
    let no_contexts = HashMap::new();
    let index = ConflictIndex::new(&bindings, &no_contexts);

    assert_eq!(index.partner(&bindings[0]), Some("Painel"));
    assert_eq!(index.partner(&bindings[1]), Some("Marcador"));
    assert_eq!(index.partner(&bindings[2]), None);
    assert_eq!(index.partner(&bindings[4]), None);
    assert_eq!(index.partner(&bindings[6]), None);
    assert_eq!(index.conflict_count(), 2);
}

#[test]
fn update_binding_list_changes_every_binding_with_the_name() {
    let mut list = Some(vec![
        binding("a:find", "Buscar no bloco", Some("ctrl-f")),
        binding("a:find", "Buscar no terminal", Some("ctrl-f")),
        binding("a:other", "Outra", Some("ctrl-o")),
    ]);
    let new_trigger = Some(Keystroke::parse("ctrl-shift-F").unwrap());
    update_binding_list("a:find", new_trigger.clone(), &mut list);

    let list = list.unwrap();
    assert_eq!(list[0].trigger, new_trigger);
    assert_eq!(list[1].trigger, new_trigger);
    assert_eq!(list[2].trigger, Some(Keystroke::parse("ctrl-o").unwrap()));
}

#[test]
fn update_binding_list_ignores_empty_names() {
    let mut list = Some(vec![binding("", "Sem nome", Some("ctrl-o"))]);
    update_binding_list("", None, &mut list);
    assert!(list.unwrap()[0].trigger.is_some());
}

#[test]
fn kikito_group_without_default_keys_says_so() {
    let first = KeybindingRow::from((None, &binding("workspace:open_local_browser", "A", None)));
    let second = KeybindingRow::from((
        None,
        &binding(
            "project_buttons:create_new_project",
            "B",
            Some("ctrl-alt-t"),
        ),
    ));
    let defaults = HashMap::from([
        ("workspace:open_local_browser".to_owned(), None),
        ("project_buttons:create_new_project".to_owned(), None),
    ]);

    assert_eq!(
        group_count_text(KeybindingCategory::Kikito, &[&first, &second], &defaults),
        "ações novas, ainda sem tecla padrão"
    );
    assert_eq!(
        group_count_text(KeybindingCategory::General, &[&first, &second], &defaults),
        "2"
    );

    let with_default = HashMap::from([(
        "workspace:open_local_browser".to_owned(),
        Some(Keystroke::parse("ctrl-b").unwrap()),
    )]);
    assert_eq!(
        group_count_text(KeybindingCategory::Kikito, &[&first], &with_default),
        "1"
    );
}

#[test]
fn rows_sort_into_group_order() {
    let mut rows = [
        binding("workspace:increase_font_size", "Geral", None),
        binding("terminal:clear_buffer", "Terminal", None),
        binding("project_buttons:create_new_project", "Kikito", None),
        binding("workspace:new_tab", "Abas", None),
    ]
    .iter()
    .map(|b| KeybindingRow::from((None, b)))
    .collect::<Vec<_>>();
    sort_rows_by_group(&mut rows);

    let order = rows.iter().map(|row| row.category()).collect::<Vec<_>>();
    assert_eq!(
        order,
        vec![
            KeybindingCategory::Kikito,
            KeybindingCategory::TabsAndPanes,
            KeybindingCategory::Terminal,
            KeybindingCategory::General,
        ]
    );
}

#[test]
fn conflicts_require_contexts_that_can_be_active_together() {
    let bindings = vec![
        binding("terminal:marker", "Marcador", Some("ctrl-shift-B")),
        binding("workspace:panel", "Painel", Some("ctrl-shift-B")),
        binding("workspace:other", "Outra", Some("ctrl-shift-B")),
    ];
    let contexts = HashMap::from([
        (
            "terminal:marker".to_owned(),
            vec![ContextPredicate::Identifier("Terminal")],
        ),
        (
            "workspace:panel".to_owned(),
            vec![ContextPredicate::Identifier("Workspace")],
        ),
        (
            "workspace:other".to_owned(),
            vec![ContextPredicate::Identifier("Workspace")],
        ),
    ]);
    let index = ConflictIndex::new(&bindings, &contexts);

    assert_eq!(index.partner(&bindings[0]), None);
    assert_eq!(index.partner(&bindings[1]), Some("Outra"));
    assert_eq!(index.conflict_count(), 2);
}
