//! Keys and shortcuts, as the DevTools protocol describes them.

use serde_json::{Value, json};

const ALT: u32 = 1;
const CONTROL: u32 = 2;
const META: u32 = 4;
const SHIFT: u32 = 8;

#[derive(Debug, PartialEq)]
pub(crate) struct Key {
    pub key: String,
    pub code: String,
    /// Windows virtual key code; zero when the character has no key of its own.
    pub virtual_code: u32,
    /// What the key types, empty for keys and shortcuts that type nothing.
    pub text: String,
    pub modifiers: u32,
}

impl Key {
    fn event(&self, kind: &str) -> Value {
        let mut event = json!({
            "type": kind,
            "key": self.key,
            "code": self.code,
            "windowsVirtualKeyCode": self.virtual_code,
            "nativeVirtualKeyCode": self.virtual_code,
            "modifiers": self.modifiers,
        });
        if kind == "keyDown" && !self.text.is_empty() {
            event["text"] = json!(self.text);
        }
        event
    }

    /// The events of holding the modifiers, pressing the key and releasing everything.
    pub(crate) fn events(&self) -> Vec<Value> {
        let held: Vec<Key> = [CONTROL, SHIFT, ALT, META]
            .into_iter()
            .filter(|bit| self.modifiers & bit != 0 && modifier_key(*bit).key != self.key)
            .map(modifier_key)
            .collect();
        let mut events: Vec<Value> = held.iter().map(|key| key.event("rawKeyDown")).collect();
        events.push(self.event(if self.text.is_empty() {
            "rawKeyDown"
        } else {
            "keyDown"
        }));
        events.push(self.event("keyUp"));
        events.extend(held.iter().rev().map(|key| {
            let mut event = key.event("keyUp");
            event["modifiers"] = json!(0);
            event
        }));
        events
    }

    pub(crate) fn is_modifier(&self) -> bool {
        matches!(self.key.as_str(), "Control" | "Shift" | "Alt" | "Meta")
    }
}

fn modifier_key(bit: u32) -> Key {
    let (key, code, virtual_code) = match bit {
        CONTROL => ("Control", "ControlLeft", 17),
        SHIFT => ("Shift", "ShiftLeft", 16),
        ALT => ("Alt", "AltLeft", 18),
        _ => ("Meta", "MetaLeft", 91),
    };
    Key {
        key: key.to_owned(),
        code: code.to_owned(),
        virtual_code,
        text: String::new(),
        modifiers: bit,
    }
}

fn modifier(name: &str) -> Option<u32> {
    Some(match name.to_ascii_lowercase().as_str() {
        "control" | "ctrl" => CONTROL,
        "shift" => SHIFT,
        "alt" => ALT,
        "meta" | "cmd" | "win" => META,
        _ => return None,
    })
}

/// Reads `Enter`, `a`, `Control+k`, `Control+Shift+Tab` or `Control++`.
pub(crate) fn parse(shortcut: &str) -> Result<Key, String> {
    let invalid = || {
        format!(
            "tecla não reconhecida: {shortcut}. Use Enter, Tab, Escape, Space, Backspace, Delete, \
             Insert, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Home, End, PageUp, PageDown, F1 a \
             F12 ou um caractere, com Control+, Shift+, Alt+ ou Meta+ antes se preciso. Para \
             escrever um texto, use browser_type."
        )
    };
    let mut rest = shortcut;
    let mut modifiers = 0;
    while let Some((name, tail)) = rest.split_once('+') {
        let Some(bit) = modifier(name.trim()).filter(|_| !tail.is_empty()) else {
            break;
        };
        modifiers |= bit;
        rest = tail;
    }
    let name = if rest.chars().count() == 1 {
        rest
    } else {
        rest.trim()
    };
    let mut key = if let Some(bit) = modifier(name) {
        modifier_key(bit)
    } else if let Some(key) = named(name) {
        key
    } else {
        let mut characters = name.chars();
        match (characters.next(), characters.next()) {
            (Some(character), None) => typed(character, modifiers & SHIFT != 0),
            _ => return Err(invalid()),
        }
    };
    key.modifiers |= modifiers;
    if modifiers & (CONTROL | ALT | META) != 0 {
        key.text.clear();
    }
    Ok(key)
}

fn named(name: &str) -> Option<Key> {
    let (key, code, virtual_code, text) = match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => ("Enter", "Enter", 13, "\r"),
        "tab" => ("Tab", "Tab", 9, ""),
        "escape" | "esc" => ("Escape", "Escape", 27, ""),
        "backspace" => ("Backspace", "Backspace", 8, ""),
        "delete" | "del" => ("Delete", "Delete", 46, ""),
        "insert" => ("Insert", "Insert", 45, ""),
        "arrowup" | "up" => ("ArrowUp", "ArrowUp", 38, ""),
        "arrowdown" | "down" => ("ArrowDown", "ArrowDown", 40, ""),
        "arrowleft" | "left" => ("ArrowLeft", "ArrowLeft", 37, ""),
        "arrowright" | "right" => ("ArrowRight", "ArrowRight", 39, ""),
        "home" => ("Home", "Home", 36, ""),
        "end" => ("End", "End", 35, ""),
        "pageup" => ("PageUp", "PageUp", 33, ""),
        "pagedown" => ("PageDown", "PageDown", 34, ""),
        "space" | " " => (" ", "Space", 32, " "),
        lower => {
            let number: u32 = lower.strip_prefix('f')?.parse().ok()?;
            if !(1..=12).contains(&number) {
                return None;
            }
            let name = format!("F{number}");
            return Some(Key {
                key: name.clone(),
                code: name,
                virtual_code: 111 + number,
                text: String::new(),
                modifiers: 0,
            });
        }
    };
    Some(Key {
        key: key.to_owned(),
        code: code.to_owned(),
        virtual_code,
        text: text.to_owned(),
        modifiers: 0,
    })
}

/// A character key of the US layout, the one web pages take `code` from.
fn typed(character: char, shift: bool) -> Key {
    let character = if shift {
        character.to_uppercase().next().unwrap_or(character)
    } else {
        character
    };
    let (code, virtual_code) = match character {
        'a'..='z' | 'A'..='Z' => {
            let upper = character.to_ascii_uppercase();
            (format!("Key{upper}"), u32::from(upper))
        }
        '0'..='9' => (format!("Digit{character}"), u32::from(character)),
        ';' | ':' => ("Semicolon".to_owned(), 186),
        '=' | '+' => ("Equal".to_owned(), 187),
        ',' | '<' => ("Comma".to_owned(), 188),
        '-' | '_' => ("Minus".to_owned(), 189),
        '.' | '>' => ("Period".to_owned(), 190),
        '/' | '?' => ("Slash".to_owned(), 191),
        '`' | '~' => ("Backquote".to_owned(), 192),
        '[' | '{' => ("BracketLeft".to_owned(), 219),
        '\\' | '|' => ("Backslash".to_owned(), 220),
        ']' | '}' => ("BracketRight".to_owned(), 221),
        '\'' | '"' => ("Quote".to_owned(), 222),
        _ => (String::new(), 0),
    };
    Key {
        key: character.to_string(),
        code,
        virtual_code,
        text: character.to_string(),
        modifiers: if character.is_ascii_uppercase() {
            SHIFT
        } else {
            0
        },
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
