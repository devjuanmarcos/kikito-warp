use serde_json::Value;

const MAXIMUM_TARGET: usize = 160;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepKind {
    Read,
    Search,
    Edit,
    Run,
    Web,
    Agent,
    Question,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepState {
    Running,
    Done,
    Failed,
}

/// One tool call of Claude.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    pub kind: StepKind,
    pub target: String,
    pub state: StepState,
    /// Lines added and removed.
    pub change: Option<(usize, usize)>,
}

impl Step {
    pub(crate) fn from_call(name: &str, input: &Value) -> Self {
        let field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| input[*key].as_str())
                .map(str::to_owned)
        };
        let (kind, target) = match name {
            "Read" | "NotebookRead" => (StepKind::Read, field(&["file_path", "notebook_path"])),
            "Grep" | "Glob" | "LS" => (StepKind::Search, field(&["pattern", "path"])),
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => {
                (StepKind::Edit, field(&["file_path", "notebook_path"]))
            }
            "Bash" | "PowerShell" => (StepKind::Run, field(&["command"])),
            "WebFetch" | "WebSearch" => (StepKind::Web, field(&["url", "query"])),
            "Agent" | "Task" => (StepKind::Agent, field(&["description"])),
            "AskUserQuestion" => (
                StepKind::Question,
                input["questions"][0]["question"]
                    .as_str()
                    .map(str::to_owned),
            ),
            _ => (StepKind::Other, None),
        };
        let target = target.unwrap_or_else(|| readable_tool(name));
        Self {
            kind,
            target: one_line(&target),
            state: StepState::Running,
            change: None,
        }
    }

    pub(crate) fn finish(&mut self, failed: bool, result: &Value) {
        self.state = if failed {
            StepState::Failed
        } else {
            StepState::Done
        };
        if self.kind == StepKind::Edit && !failed {
            self.change = changed_lines(result);
        }
    }
}

/// `mcp__kikito__browser_open` reads as `kikito · browser_open`.
fn readable_tool(name: &str) -> String {
    match name
        .strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
    {
        Some((server, tool)) => format!("{server} · {tool}"),
        None => name.to_owned(),
    }
}

fn one_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let mut short: String = line.chars().take(MAXIMUM_TARGET).collect();
    if line.chars().nth(MAXIMUM_TARGET).is_some() {
        short.push('…');
    }
    short
}

fn changed_lines(result: &Value) -> Option<(usize, usize)> {
    let hunks = result["structuredPatch"].as_array()?;
    let lines = || {
        hunks
            .iter()
            .filter_map(|hunk| hunk["lines"].as_array())
            .flatten()
            .filter_map(Value::as_str)
    };
    let added = lines().filter(|line| line.starts_with('+')).count();
    let removed = lines().filter(|line| line.starts_with('-')).count();
    if hunks.is_empty() {
        let written = result["content"].as_str()?.lines().count();
        return Some((written, 0));
    }
    Some((added, removed))
}

/// "Leu 2 arquivos, editou 1 arquivo, rodou 3 comandos".
pub fn summary(steps: &[Step]) -> String {
    let count = |kind| steps.iter().filter(|step| step.kind == kind).count();
    let files = |kind| {
        let mut targets: Vec<_> = steps
            .iter()
            .filter(|step| step.kind == kind)
            .map(|step| &step.target)
            .collect();
        targets.sort();
        targets.dedup();
        targets.len()
    };
    let parts = [
        phrase("leu", files(StepKind::Read), "arquivo", "arquivos"),
        phrase("fez", count(StepKind::Search), "busca", "buscas"),
        phrase("editou", files(StepKind::Edit), "arquivo", "arquivos"),
        phrase("rodou", count(StepKind::Run), "comando", "comandos"),
        phrase("consultou a web", count(StepKind::Web), "vez", "vezes"),
        phrase("chamou", count(StepKind::Agent), "agente", "agentes"),
        phrase("fez", count(StepKind::Question), "pergunta", "perguntas"),
        phrase("usou", count(StepKind::Other), "ferramenta", "ferramentas"),
    ];
    let text = parts.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let mut characters = text.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => text,
    }
}

fn phrase(verb: &str, count: usize, one: &str, many: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("{verb} 1 {one}")),
        _ => Some(format!("{verb} {count} {many}")),
    }
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
