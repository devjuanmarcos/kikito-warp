use super::super::shortcuts::should_intercept;
use super::{Modifiers, keystroke_for_virtual_key};
use crate::keymap::Keystroke;

const TAB: u32 = 0x09;
const P: u32 = 0x50;
const C: u32 = 0x43;
const ONE: u32 = 0x31;
const F5: u32 = 0x74;

fn ctrl() -> Modifiers {
    Modifiers {
        ctrl: true,
        ..Default::default()
    }
}

fn ctrl_shift() -> Modifiers {
    Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    }
}

fn parse(sources: &[&str]) -> Vec<Keystroke> {
    sources
        .iter()
        .map(|source| Keystroke::parse(source).unwrap())
        .collect()
}

#[test]
fn virtual_keys_map_to_keymap_keystrokes() {
    let cases = [
        (TAB, ctrl(), "ctrl-tab"),
        (TAB, ctrl_shift(), "ctrl-shift-tab"),
        (P, ctrl(), "ctrl-p"),
        (P, ctrl_shift(), "ctrl-shift-P"),
        (ONE, ctrl(), "ctrl-1"),
        (F5, Modifiers::default(), "f5"),
        (0x21, ctrl(), "ctrl-pageup"),
    ];
    for (virtual_key, modifiers, expected) in cases {
        assert_eq!(
            keystroke_for_virtual_key(virtual_key, modifiers),
            Some(Keystroke::parse(expected).unwrap()),
            "{expected}"
        );
    }
    assert_eq!(keystroke_for_virtual_key(ONE, ctrl_shift()), None);
    assert_eq!(keystroke_for_virtual_key(0x10, ctrl()), None);
}

#[test]
fn intercepts_only_listed_app_shortcuts() {
    let accelerators = parse(&["ctrl-tab", "ctrl-shift-tab", "ctrl-p"]);
    for listed in ["ctrl-tab", "ctrl-shift-tab", "ctrl-p"] {
        assert!(
            should_intercept(&Keystroke::parse(listed).unwrap(), &accelerators),
            "{listed}"
        );
    }
    for unlisted in ["ctrl-shift-P", "ctrl-t", "alt-tab", "tab"] {
        assert!(
            !should_intercept(&Keystroke::parse(unlisted).unwrap(), &accelerators),
            "{unlisted}"
        );
    }
}

#[test]
fn never_intercepts_typing_or_page_editing_shortcuts() {
    let accelerators = parse(&["a", "f5", "ctrl-c", "ctrl-v", "ctrl-a", "ctrl-f", "ctrl-l"]);
    for page_key in ["a", "f5", "ctrl-c", "ctrl-v", "ctrl-a", "ctrl-f", "ctrl-l"] {
        assert!(
            !should_intercept(&Keystroke::parse(page_key).unwrap(), &accelerators),
            "{page_key}"
        );
    }
    let copy = keystroke_for_virtual_key(C, ctrl()).unwrap();
    assert!(!should_intercept(&copy, &accelerators));
}
