use super::*;

#[test]
fn an_unknown_action_suggests_the_closest_ones() {
    assert_eq!(similar_actions("tab.lst").first(), Some(&"tab.list"));
    assert!(similar_actions("project.open").contains(&"project.list"));
    assert!(similar_actions("xyz").is_empty());
}

#[test]
fn errors_say_what_to_do_next() {
    let error = |code| ControlError::new(code, "motivo");
    let text = explain(ActionKind::FileOpen, &error(ErrorCode::InvalidParams));
    assert!(text.contains("motivo") && text.contains("path"), "{text}");
    let text = explain(ActionKind::TabActivate, &error(ErrorCode::StaleTarget));
    assert!(text.contains("tab.list"), "{text}");
    let text = explain(
        ActionKind::SurfaceEnvironmentRun,
        &error(ErrorCode::InvalidParams),
    );
    assert_eq!(text, "motivo");
}

#[test]
fn every_action_has_a_params_example() {
    for kind in ActionKind::ALL {
        assert!(params_example(kind.metadata().parameter_spec).is_object());
    }
}
