//! What Claude Code shows on the terminal and does not write to disk: the dialog that waits for an
//! answer and the permission mode.

/// Rows of context kept above the question of a dialog.
const MAXIMUM_CONTEXT: usize = 14;
/// Rows that the description of an option may take.
const MAXIMUM_DESCRIPTION: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Choice {
    /// The digit that picks this option.
    pub number: u8,
    pub label: String,
    pub description: String,
    /// Picking it opens a text field in the terminal.
    pub needs_text: bool,
}

/// A numbered dialog, such as a permission request or a question.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Dialog {
    /// What the dialog is about, e.g. the command to run.
    pub context: Vec<String>,
    /// Whether rows of `context` were left out.
    pub shortened: bool,
    pub question: String,
    pub choices: Vec<Choice>,
    pub highlighted: u8,
    /// Several options can be marked, which a single digit cannot answer.
    pub multiple: bool,
    /// Whether the dialog names its keys below the options, which a list in a message never does.
    pub names_keys: bool,
}

impl Dialog {
    /// Whether both are the same request, whichever option is highlighted.
    pub fn asks_the_same(&self, other: &Self) -> bool {
        self.question == other.question
            && self.context == other.context
            && self.choices == other.choices
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionMode {
    Ask,
    AcceptEdits,
    Plan,
    Auto,
    DontAsk,
    Bypass,
}

struct Row<'a> {
    number: u8,
    label: &'a str,
    highlighted: bool,
}

/// The last dialog on the screen, if one is open.
pub fn dialog(screen: &str) -> Option<Dialog> {
    let lines: Vec<&str> = screen.lines().map(content).collect();
    let current = lines
        .iter()
        .rposition(|line| option_row(line).is_some_and(|row| row.highlighted))?;
    let highlighted = option_row(lines[current])?.number;
    let mut rows = vec![current];
    let mut number = highlighted;
    while number > 1 {
        let first = *rows.first()?;
        let previous = (first.saturating_sub(MAXIMUM_DESCRIPTION + 1)..first)
            .rev()
            .find(|line| is_option(lines[*line], number - 1))?;
        rows.insert(0, previous);
        number -= 1;
    }
    let mut number = highlighted;
    loop {
        let last = *rows.last()?;
        let end = (last + MAXIMUM_DESCRIPTION + 2).min(lines.len());
        let Some(next) = (last + 1..end).find(|line| is_option(lines[*line], number + 1)) else {
            break;
        };
        rows.push(next);
        number += 1;
    }
    let first = *rows.first()?;
    let above = lines[..first].iter().rposition(|line| !line.is_empty())?;
    // A numbered list typed in the prompt box looks the same, but starts right below its border.
    if rows.len() < 2 || is_rule(lines[above]) {
        return None;
    }
    let choices: Vec<Choice> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let row = option_row(lines[*line])?;
            let end = rows.get(index + 1).copied().unwrap_or(lines.len());
            Some(Choice {
                number: row.number,
                label: row.label.to_owned(),
                description: description(&lines[line + 1..end]),
                needs_text: row.label.starts_with("Type "),
            })
        })
        .collect();
    let multiple = choices.iter().any(|choice| {
        ["[ ]", "[x]", "[✔]", "[✓]", "☐", "☒", "◯", "◉"]
            .iter()
            .any(|mark| choice.label.starts_with(mark))
    });
    let last = *rows.last()?;
    let names_keys = lines[last + 1..].iter().any(|line| {
        let line = line.to_lowercase();
        line.contains("esc to cancel") || line.contains("enter to select")
    });
    let (context, shortened) = context(&lines[..above]);
    Some(Dialog {
        context,
        shortened,
        question: lines[above].to_owned(),
        choices,
        highlighted,
        multiple,
        names_keys,
    })
}

/// The mode named in the footer of Claude Code. `None` when the footer doesn't tell.
pub fn permission_mode(screen: &str) -> Option<PermissionMode> {
    const FOOTERS: [(&str, PermissionMode); 7] = [
        ("accept edits on", PermissionMode::AcceptEdits),
        ("plan mode on", PermissionMode::Plan),
        ("auto mode on", PermissionMode::Auto),
        ("bypass permissions on", PermissionMode::Bypass),
        ("don't ask on", PermissionMode::DontAsk),
        ("manual mode on", PermissionMode::Ask),
        ("? for shortcuts", PermissionMode::Ask),
    ];
    // The footer sits below the prompt box, so an answer that quotes it is not taken for it.
    let lines: Vec<&str> = screen.lines().map(content).collect();
    let border = lines.iter().rposition(|line| is_rule(line))?;
    lines[border..].iter().find_map(|line| {
        FOOTERS
            .iter()
            .find(|(text, _)| line.contains(text))
            .map(|(_, mode)| *mode)
    })
}

fn content(line: &str) -> &str {
    line.trim_matches(|character: char| character.is_whitespace() || character == '│')
}

fn is_rule(line: &str) -> bool {
    line.chars().filter(|character| *character == '─').count() >= 10
}

fn option_row(line: &str) -> Option<Row<'_>> {
    let (highlighted, line) = match line.strip_prefix('❯') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, line),
    };
    let (number, label) = line.split_once(". ")?;
    let label = label.trim();
    let number = number
        .parse::<u8>()
        .ok()
        .filter(|number| (1..=9).contains(number))?;
    (!label.is_empty()).then_some(Row {
        number,
        label,
        highlighted,
    })
}

fn is_option(line: &str, number: u8) -> bool {
    option_row(line).is_some_and(|row| row.number == number)
}

fn description(lines: &[&str]) -> String {
    lines
        .iter()
        .take_while(|line| !line.is_empty() && !is_rule(line))
        .copied()
        .collect::<Vec<_>>()
        .join(" ")
}

fn context(lines: &[&str]) -> (Vec<String>, bool) {
    let start = lines
        .iter()
        .rposition(|line| is_rule(line))
        .map_or(0, |line| line + 1);
    let rows: Vec<_> = lines[start..]
        .iter()
        .filter(|line| !line.is_empty() && !line.chars().all(|character| character == '╌'))
        .map(|line| (*line).to_owned())
        .collect();
    let hidden = rows.len().saturating_sub(MAXIMUM_CONTEXT);
    (rows[hidden..].to_vec(), hidden > 0)
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
