//! What the user points at in a page, written as one line for the coding agent in the terminal.
//!
//! Everything here comes from the page, which is not trusted: the line must not break into a second
//! one, hide text from the user, or grow without limit.

use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

const PICK: &str = include_str!("picker.js");
const CANCEL: &str = "window.__kikitoPick?.()";
const MAX_ELEMENTS: usize = 10;
const MAX_NAME: usize = 80;
const MAX_SELECTOR: usize = 200;
const MAX_SOURCE: usize = 160;
const MAX_ADDRESS: usize = 200;

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub(super) struct PickedElement {
    selector: String,
    name: String,
    width: i64,
    height: i64,
    component: Option<String>,
    source: Option<String>,
}

/// `Runtime.evaluate` parameters that let the user choose, answered once they do.
pub(super) fn pick_params() -> String {
    json!({ "expression": PICK, "awaitPromise": true, "returnByValue": true }).to_string()
}

pub(super) fn cancel_params() -> String {
    json!({ "expression": CANCEL }).to_string()
}

/// The chosen elements in the answer to [`pick_params`]; none when the user gave up.
pub(super) fn picked_elements(response: &str) -> Result<Vec<PickedElement>, String> {
    let mut response: Value = serde_json::from_str(response).map_err(|error| error.to_string())?;
    if let Some(exception) = response.get("exceptionDetails") {
        return Err(format!("falha do script na página: {}", exception["text"]));
    }
    match response["result"]["value"].take() {
        Value::Null => Ok(Vec::new()),
        elements => serde_json::from_value(elements).map_err(|error| error.to_string()),
    }
}

/// Points an agent at elements of the page `target`.
pub(super) fn elements_reference(
    elements: &[PickedElement],
    address: &Url,
    target: Option<&str>,
) -> String {
    let label = if elements.len() == 1 {
        "Elemento"
    } else {
        "Elementos"
    };
    let elements: Vec<_> = elements
        .iter()
        .take(MAX_ELEMENTS)
        .map(describe_element)
        .collect();
    reference(&format!("{label} {}", elements.join("; ")), address, target)
}

/// Points an agent at the whole page `target`.
pub(super) fn page_reference(title: &str, address: &Url, target: Option<&str>) -> String {
    let title = quoted(title);
    reference(format!("Página {title}").trim_end(), address, target)
}

fn reference(subject: &str, address: &Url, target: Option<&str>) -> String {
    let address = clean(&public_address(address), MAX_ADDRESS);
    let target = target
        .map(|target| format!(" · target_id {}", clean(target, 64)))
        .unwrap_or_default();
    format!("[{subject} · {address}{target}] ")
}

fn describe_element(element: &PickedElement) -> String {
    let mut parts = vec![
        format!(
            "{} {}",
            quoted(&element.name),
            clean(&element.selector, MAX_SELECTOR)
        )
        .trim_start()
        .to_owned(),
    ];
    let component = element.component.as_deref().map(|name| label(name, 60));
    let source = element
        .source
        .as_deref()
        .map(|path| label(&path.replace('\\', "/"), MAX_SOURCE));
    parts.extend(match (component, source) {
        (Some(component), Some(source)) => Some(format!("{component} em {source}")),
        (Some(origin), None) | (None, Some(origin)) => Some(origin),
        (None, None) => None,
    });
    parts.push(format!("{}×{}", element.width, element.height));
    parts.join(" · ")
}

/// The address without what may carry a credential. A fragment is kept when it is a route.
fn public_address(address: &Url) -> String {
    let mut address = address.clone();
    address.set_query(None);
    let route = address
        .fragment()
        .filter(|fragment| fragment.starts_with('/') || fragment.starts_with("!/"))
        .map(|fragment| fragment.split('?').next().unwrap_or_default().to_owned());
    address.set_fragment(route.as_deref());
    // Fails only for addresses that cannot have a user, such as about:blank.
    let _ = address.set_username("");
    let _ = address.set_password(None);
    address.to_string()
}

fn quoted(text: &str) -> String {
    let text = label(text, MAX_NAME);
    if text.is_empty() {
        text
    } else {
        format!("\"{text}\"")
    }
}

/// Page text that cannot close the quotes or brackets around it.
fn label(text: &str, limit: usize) -> String {
    clean(text, limit)
        .replace('"', "'")
        .replace('[', "(")
        .replace(']', ")")
}

/// One visible line of at most `limit` characters.
fn clean(text: &str, limit: usize) -> String {
    let visible: String = text
        .chars()
        .filter(|character| !is_invisible(*character))
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let line = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= limit {
        return line;
    }
    let mut short: String = line.chars().take(limit).collect();
    short.push('…');
    short
}

/// Characters that could carry text the user does not see, or reorder what they do.
fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

#[cfg(test)]
#[path = "picker_tests.rs"]
mod tests;
