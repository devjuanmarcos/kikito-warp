use super::*;

const PERMISSION: &str = "\
● Vou apagar a pasta de saída.

────────────────────────────────────────
 Bash command

   rm -rf dist
   Apaga a saída do build

 Do you want to proceed?
 ❯ 1. Yes
   2. Yes, and don't ask again for rm commands in
      D:\\projeto
   3. No

 Esc to cancel · Tab to amend
";

const QUESTION: &str = "\
────────────────────────────────────────
 ☐ Banco

Qual banco usar?

  1. Postgres
     Já roda no projeto
❯ 2. SQLite
     Um arquivo só
  3. Type something.
────────────────────────────────────────
  4. Chat about this

Enter to select · ↑/↓ to navigate · Esc to cancel
";

fn labels(dialog: &Dialog) -> Vec<&str> {
    dialog
        .choices
        .iter()
        .map(|choice| choice.label.as_str())
        .collect()
}

#[test]
fn reads_a_permission_request() {
    let dialog = dialog(PERMISSION).unwrap();
    assert_eq!(dialog.question, "Do you want to proceed?");
    assert_eq!(
        dialog.context,
        ["Bash command", "rm -rf dist", "Apaga a saída do build"]
    );
    assert_eq!(
        labels(&dialog),
        ["Yes", "Yes, and don't ask again for rm commands in", "No"]
    );
    assert_eq!(dialog.choices[1].description, "D:\\projeto");
    assert!(dialog.names_keys && !dialog.multiple && !dialog.shortened);
}

#[test]
fn reads_a_question_with_the_second_option_highlighted() {
    let dialog = dialog(QUESTION).unwrap();
    assert_eq!(dialog.question, "Qual banco usar?");
    assert_eq!(
        labels(&dialog),
        ["Postgres", "SQLite", "Type something.", "Chat about this"]
    );
    assert_eq!(dialog.highlighted, 2);
    assert_eq!(dialog.choices[0].description, "Já roda no projeto");
    assert!(dialog.choices[2].needs_text && !dialog.choices[3].needs_text);
}

#[test]
fn marks_a_question_with_several_answers() {
    let screen = QUESTION.replace("1. ", "1. [ ] ").replace("2. ", "2. [✔] ");
    assert!(dialog(&screen).unwrap().multiple);
}

#[test]
fn a_list_typed_in_the_prompt_box_is_not_a_dialog() {
    let rule = "─".repeat(40);
    let screen = format!("● Pronto.\n\n{rule}\n❯ 1. isso\n  2. aquilo\n{rule}\n  ? for shortcuts");
    assert_eq!(dialog(&screen), None);
}

#[test]
fn a_list_in_an_old_message_names_no_keys() {
    let rule = "─".repeat(40);
    let screen = format!("● Oi\n\n❯ 1. isso\n  2. aquilo\n\n{rule}\n❯\n{rule}\n  ? for shortcuts");
    assert!(dialog(&screen).is_none_or(|dialog| !dialog.names_keys));
}

#[test]
fn moving_the_highlight_does_not_change_the_request() {
    let first = dialog(PERMISSION).unwrap();
    let moved = PERMISSION
        .replace("❯ 1.", "  1.")
        .replace("  3. No", "❯ 3. No");
    let moved = dialog(&moved).unwrap();
    assert_eq!(moved.highlighted, 3);
    assert!(first.asks_the_same(&moved));
    let other = dialog(&PERMISSION.replace("dist", "src")).unwrap();
    assert!(!first.asks_the_same(&other));
}

#[test]
fn says_when_the_context_was_cut() {
    let long = PERMISSION.replace("   rm -rf dist\n", &"   linha\n".repeat(30));
    let dialog = dialog(&long).unwrap();
    assert!(dialog.shortened);
    assert_eq!(dialog.context.len(), MAXIMUM_CONTEXT);
}

#[test]
fn reads_the_mode_only_below_the_prompt_box() {
    let rule = "─".repeat(40);
    let screen = |footer: &str| format!("● plan mode on\n{rule}\n❯\n{rule}\n  {footer}");
    assert_eq!(
        permission_mode(&screen("⏵⏵ accept edits on (shift+tab to cycle)")),
        Some(PermissionMode::AcceptEdits)
    );
    assert_eq!(
        permission_mode(&screen("? for shortcuts")),
        Some(PermissionMode::Ask)
    );
    assert_eq!(permission_mode(&screen("")), None);
    assert_eq!(permission_mode("plan mode on"), None);
}
