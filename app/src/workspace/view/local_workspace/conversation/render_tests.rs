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
