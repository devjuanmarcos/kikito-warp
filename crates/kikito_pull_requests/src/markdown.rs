//! Pull request texts as plain markdown: review bots fill them with HTML and hidden notes.

const COMMENT_START: &str = "<!--";
const COMMENT_END: &str = "-->";
/// Tags GitHub accepts in a comment, with whether they break the line.
const TAGS: [(&str, bool); 40] = [
    ("a", false),
    ("b", false),
    ("blockquote", true),
    ("br", true),
    ("center", true),
    ("code", false),
    ("dd", true),
    ("del", false),
    ("details", true),
    ("div", true),
    ("dl", true),
    ("dt", true),
    ("em", false),
    ("h1", true),
    ("h2", true),
    ("h3", true),
    ("h4", true),
    ("hr", true),
    ("i", false),
    ("img", false),
    ("ins", false),
    ("kbd", false),
    ("li", true),
    ("ol", true),
    ("p", true),
    ("picture", false),
    ("pre", true),
    ("source", false),
    ("span", false),
    ("strong", false),
    ("sub", false),
    ("summary", true),
    ("sup", false),
    ("table", true),
    ("tbody", true),
    ("td", true),
    ("th", true),
    ("thead", true),
    ("tr", true),
    ("ul", true),
];

/// Drops HTML and turns pictures into links, leaving code as it is.
pub fn clean_markdown(source: &str) -> String {
    let source = source.replace("\r\n", "\n");
    let mut cleaned = String::with_capacity(source.len());
    let mut rest = source.as_str();
    while let Some(character) = rest.chars().next() {
        let length = match character {
            '`' => {
                let length = code_length(rest);
                cleaned.push_str(&rest[..length]);
                length
            }
            '<' => match html(rest) {
                Some((length, breaks)) => {
                    if breaks && !cleaned.ends_with('\n') {
                        cleaned.push('\n');
                    }
                    length
                }
                None => {
                    cleaned.push(character);
                    1
                }
            },
            '!' => match picture(rest) {
                Some((length, name, address)) => {
                    // A picture inside a link becomes the text of the link.
                    if cleaned.ends_with('[') {
                        cleaned.push_str(name);
                    } else {
                        cleaned.push_str(&format!("[{name}]({address})"));
                    }
                    length
                }
                None => {
                    cleaned.push(character);
                    1
                }
            },
            other => {
                cleaned.push(other);
                other.len_utf8()
            }
        };
        rest = &rest[length..];
    }
    without_repeated_blanks(&cleaned)
}

/// Bytes until the end of the code that opens `text`, or of its marks when it never closes.
fn code_length(text: &str) -> usize {
    let marks = text.len() - text.trim_start_matches('`').len();
    let fence = &text[..marks];
    let body = &text[marks..];
    let end = body
        .match_indices(fence)
        .find(|(start, _)| {
            !body[..*start].ends_with('`') && !body[start + marks..].starts_with('`')
        })
        .map(|(start, _)| start);
    match end {
        // Inline code stays in its paragraph.
        Some(end) if marks >= 3 || !body[..end].contains("\n\n") => marks + end + marks,
        None if marks >= 3 => text.len(),
        _ => marks,
    }
}

/// Bytes of the hidden note or known tag that opens `text`, and whether it breaks the line.
fn html(text: &str) -> Option<(usize, bool)> {
    if text.starts_with(COMMENT_START) {
        let end = text
            .find(COMMENT_END)
            .map_or(text.len(), |end| end + COMMENT_END.len());
        return Some((end, false));
    }
    let name = text[1..].trim_start_matches('/');
    let name_length = name
        .find(|character: char| !character.is_ascii_alphanumeric())
        .unwrap_or(name.len());
    let (_, breaks) = TAGS
        .iter()
        .find(|(tag, _)| tag.eq_ignore_ascii_case(&name[..name_length]))?;
    let end = text.find('>')?;
    (!text[..end].contains("\n\n")).then_some((end + 1, *breaks))
}

fn picture(text: &str) -> Option<(usize, &str, &str)> {
    let body = text.strip_prefix("![")?;
    let (name, after) = body.split_once("](")?;
    if name.contains('\n') {
        return None;
    }
    let (address, _) = after.split_once(')')?;
    let length = "![".len() + name.len() + "](".len() + address.len() + ")".len();
    let name = if name.is_empty() { "imagem" } else { name };
    Some((length, name, address))
}

fn without_repeated_blanks(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in text.trim().lines() {
        let blank = line.trim().is_empty();
        if !blank || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(if blank { "" } else { line });
        }
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "markdown_tests.rs"]
mod tests;
