use super::*;

fn window(used_percentage: f64, resets_at: Option<i64>) -> Option<Window> {
    Some(Window {
        used_percentage,
        resets_at,
    })
}

#[test]
fn warns_only_near_the_end_of_the_limit() {
    assert_eq!(limit_warning(None), None);
    assert_eq!(limit_warning(window(79.9, None)), None);
    assert_eq!(
        limit_warning(window(88., None)).as_deref(),
        Some("Você usou 88% do limite de 5 horas.")
    );
    let with_time = limit_warning(window(88., Some(1_000_000_000))).unwrap();
    assert!(with_time.contains("Renova em 0"), "{with_time}");
}

#[test]
fn the_limits_button_has_a_name_before_the_first_answer() {
    assert_eq!(limits_label(None), "Limites");
    assert_eq!(limits_label(window(42.4, None)), "5h · 42%");
}

#[test]
fn the_effort_button_shows_the_current_level() {
    assert_eq!(effort_label("medium"), "Médio");
    assert_eq!(effort_label("xhigh"), "Muito alto");
    assert_eq!(effort_label("novo"), "novo");
}

#[test]
fn riskier_modes_are_offered_only_where_they_were_seen() {
    let common = [
        PermissionMode::Ask,
        PermissionMode::AcceptEdits,
        PermissionMode::Plan,
    ];
    assert_eq!(offered_modes(&[PermissionMode::Ask]), common);
    assert_eq!(
        offered_modes(&[PermissionMode::Bypass]).last(),
        Some(&PermissionMode::Bypass)
    );
}

#[test]
fn the_header_names_the_project_and_the_branch() {
    let folder = Path::new("projetos").join("loja");
    assert_eq!(place(Some(&folder), Some("main")), "loja · main");
    assert_eq!(place(Some(&folder), None), "loja");
    assert_eq!(place(None, None), "");
}
