use super::*;

fn merged(screen: &Screen, arguments: Value) -> Screen {
    screen.merged(&arguments).unwrap()
}

#[test]
fn a_device_fills_the_size_and_later_calls_change_only_what_they_name() {
    let phone = merged(&Screen::default(), json!({ "device": "celular" }));
    let metrics = phone.metrics.unwrap();
    assert_eq!((metrics.width, metrics.height), (390, 844));
    assert!(metrics.mobile);

    let dark = merged(&phone, json!({ "theme": "dark" }));
    assert_eq!(dark.metrics, phone.metrics);
    assert_eq!(dark.theme.as_deref(), Some("dark"));

    let wider = merged(&dark, json!({ "width": 768 })).metrics.unwrap();
    assert_eq!((wider.width, wider.height), (768, 844));

    assert_eq!(merged(&dark, json!({ "reset": true })), Screen::default());
}

#[test]
fn sizes_out_of_range_and_empty_calls_are_refused() {
    let screen = Screen::default();
    assert!(screen.merged(&json!({ "width": 10 })).is_err());
    assert!(screen.merged(&json!({ "scale": 9 })).is_err());
    assert!(screen.merged(&json!({})).unwrap_err().contains("device"));
}

#[test]
fn every_setting_is_sent_again_because_each_call_replaces_the_last() {
    let screen = merged(
        &Screen::default(),
        json!({ "width": 768, "height": 1024, "theme": "dark" }),
    );
    let commands = screen.commands();
    let widths: Vec<_> = commands
        .iter()
        .filter(|(method, _)| *method == "Emulation.setDeviceMetricsOverride")
        .map(|(_, params)| params["width"].as_u64())
        .collect();
    assert_eq!(widths, [Some(767), Some(768)]);
    assert!(commands.iter().any(|(method, params)| {
        *method == "Emulation.setEmulatedMedia" && params["features"][0]["value"] == "dark"
    }));
    assert_eq!(
        Screen::default().commands()[0].0,
        "Emulation.clearDeviceMetricsOverride"
    );
}
