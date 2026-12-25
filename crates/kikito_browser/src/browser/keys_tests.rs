use super::*;

#[test]
fn named_keys_and_characters_carry_their_physical_key() {
    let enter = parse("Enter").unwrap();
    assert_eq!((enter.virtual_code, enter.text.as_str()), (13, "\r"));
    assert_eq!(parse("esc").unwrap().key, "Escape");
    assert_eq!(parse("F5").unwrap().virtual_code, 116);
    let letter = parse("a").unwrap();
    assert_eq!((letter.code.as_str(), letter.text.as_str()), ("KeyA", "a"));
    assert_eq!(letter.virtual_code, 65);
    let accented = parse("ç").unwrap();
    assert_eq!((accented.code.as_str(), accented.text.as_str()), ("", "ç"));
    assert_eq!(parse(" ").unwrap().code, "Space");
}

#[test]
fn shortcuts_type_nothing_but_shift_does() {
    let shortcut = parse("Control+k").unwrap();
    assert_eq!((shortcut.key.as_str(), shortcut.text.as_str()), ("k", ""));
    assert_eq!(shortcut.modifiers, CONTROL);
    let shifted = parse("Shift+a").unwrap();
    assert_eq!((shifted.key.as_str(), shifted.text.as_str()), ("A", "A"));
    let both = parse("ctrl+shift+Tab").unwrap();
    assert_eq!(
        (both.key.as_str(), both.modifiers),
        ("Tab", CONTROL | SHIFT)
    );
    assert_eq!(parse("+").unwrap().text, "+");
    assert_eq!(parse("Control++").unwrap().key, "+");
}

#[test]
fn modifiers_are_held_around_the_key() {
    let events = parse("Control+k").unwrap().events();
    let steps: Vec<(&str, &str)> = events
        .iter()
        .map(|event| {
            (
                event["type"].as_str().unwrap(),
                event["key"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            ("rawKeyDown", "Control"),
            ("rawKeyDown", "k"),
            ("keyUp", "k"),
            ("keyUp", "Control"),
        ]
    );
    assert_eq!(events[1]["modifiers"], 2);
    assert_eq!(parse("Shift").unwrap().events().len(), 2);
}

#[test]
fn unknown_keys_explain_what_is_accepted() {
    for key in ["Foo", "Control+", "Control+Foo", "F13", "ola mundo"] {
        let error = parse(key).unwrap_err();
        assert!(error.contains("browser_type"), "{key}: {error}");
    }
}
