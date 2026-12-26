use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::Value;

use crate::steps::Step;

/// Transcripts reach hundreds of megabytes, so only their end is read.
const TAIL: u64 = 4 * 1024 * 1024;
const MAXIMUM_ITEMS: usize = 400;
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// Blocks that Claude Code adds around what the person typed.
const ADDED_BLOCKS: [&str; 8] = [
    "system-reminder",
    "task-notification",
    "local-command-caveat",
    "local-command-stdout",
    "local-command-stderr",
    "artifact-view-context",
    "bash-stdout",
    "ide_opened_file",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Item {
    User { text: String, images: usize },
    Claude { text: String },
    Steps(Vec<Step>),
    Interrupted,
    Compacted,
    Failure { text: String },
}

/// A transcript followed while Claude writes it.
#[derive(Debug)]
pub struct Transcript {
    path: PathBuf,
    offset: u64,
    items: VecDeque<Item>,
    /// Items dropped from the front, so step positions stay valid.
    dropped: usize,
    running: HashMap<String, (usize, usize)>,
    /// Record of each answer of Claude, by the position of its item.
    answers: BTreeMap<usize, String>,
    /// How long the conversation was after each record, to go back to it.
    ends: HashMap<String, usize>,
    queue: VecDeque<String>,
    model: Option<String>,
    effort: Option<String>,
    branch: Option<String>,
    context_tokens: Option<u64>,
    records: usize,
    understood: usize,
    shortened: bool,
}

impl Transcript {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            items: VecDeque::new(),
            dropped: 0,
            running: HashMap::new(),
            answers: BTreeMap::new(),
            ends: HashMap::new(),
            queue: VecDeque::new(),
            model: None,
            effort: None,
            branch: None,
            context_tokens: None,
            records: 0,
            understood: 0,
            shortened: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn items(&self) -> impl ExactSizeIterator<Item = &Item> {
        self.items.iter()
    }

    /// Position of the first item since the beginning, stable while old items are dropped. A rewind
    /// gives the positions of the abandoned items to new ones.
    pub fn first_position(&self) -> usize {
        self.dropped
    }

    /// Identifier of the record that holds the answer of Claude at `position`.
    pub fn answer_id(&self, position: usize) -> Option<&str> {
        self.answers.get(&position).map(String::as_str)
    }

    /// Messages typed while Claude works and not yet read by it.
    pub fn queued(&self) -> impl Iterator<Item = &str> {
        self.queue
            .iter()
            .map(String::as_str)
            .filter(|text| !text.is_empty())
    }

    /// Identifier of the model that wrote the last answer, e.g. `claude-opus-5-6`.
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }

    /// Effort of the last answer, or the one asked for after it, e.g. `high`.
    pub fn effort(&self) -> Option<&str> {
        self.effort.as_deref()
    }

    /// Git branch of the project when the last record was written.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn context_tokens(&self) -> Option<u64> {
        self.context_tokens
    }

    /// Whether older messages were left out.
    pub fn is_shortened(&self) -> bool {
        self.shortened
    }

    /// Whether Claude Code writes in a format that this reader does not know.
    pub fn is_unrecognized(&self) -> bool {
        self.records >= 5 && self.understood == 0
    }

    /// Reads what was written since the last call. Returns whether something changed.
    pub fn follow(&mut self) -> Result<bool> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        let length = file.metadata()?.len();
        if length < self.offset {
            *self = Self::new(std::mem::take(&mut self.path));
        }
        if length == self.offset {
            return Ok(false);
        }
        let mut cut = false;
        if length - self.offset > TAIL {
            self.offset = length - TAIL;
            self.shortened = true;
            cut = true;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(length - self.offset).read_to_end(&mut bytes)?;
        // The last line may still be half written.
        let Some(end) = bytes.iter().rposition(|byte| *byte == b'\n') else {
            return Ok(false);
        };
        let start = if cut {
            bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(0, |line| line + 1)
        } else {
            0
        };
        self.offset += end as u64 + 1;
        for line in bytes[start.min(end)..end].split(|byte| *byte == b'\n') {
            if let Ok(record) = serde_json::from_slice::<Value>(line) {
                self.read(&record);
            }
        }
        while self.items.len() > MAXIMUM_ITEMS {
            self.items.pop_front();
            self.dropped += 1;
            self.shortened = true;
        }
        let dropped = self.dropped;
        self.running.retain(|_, (item, _)| *item >= dropped);
        self.answers = self.answers.split_off(&dropped);
        Ok(true)
    }

    fn read(&mut self, record: &Value) {
        self.records += 1;
        if record["isSidechain"].as_bool() == Some(true) {
            return;
        }
        if let Some(branch) = record["gitBranch"].as_str() {
            // A detached checkout reports `HEAD`.
            self.branch = Some(branch)
                .filter(|branch| !branch.is_empty() && *branch != "HEAD")
                .map(str::to_owned);
        }
        match record["type"].as_str() {
            Some("user") => self.read_user(record),
            Some("assistant") => self.read_claude(record),
            Some("queue-operation") => self.read_queue(record),
            _ => {}
        }
        if let Some(id) = record["uuid"].as_str() {
            self.ends
                .insert(id.to_owned(), self.dropped + self.items.len());
        }
    }

    fn read_user(&mut self, record: &Value) {
        let content = &record["message"]["content"];
        let mut text = content.as_str().map(str::to_owned).unwrap_or_default();
        let mut images = 0;
        for block in content.as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(block["text"].as_str().unwrap_or_default());
                }
                Some("image") => images += 1,
                Some("tool_result") => {
                    self.understood += 1;
                    let failed = block["is_error"].as_bool() == Some(true);
                    self.finish_step(block["tool_use_id"].as_str(), failed, record);
                }
                _ => {}
            }
        }
        if record["isCompactSummary"].as_bool() == Some(true) {
            self.push(Item::Compacted);
            return;
        }
        let from_person = record["origin"]["kind"]
            .as_str()
            .is_none_or(|kind| kind == "human");
        if record["isMeta"].as_bool() == Some(true) || !from_person {
            return;
        }
        let text = typed_text(&text);
        if let Some(effort) = text
            .strip_prefix("/effort ")
            .filter(|effort| EFFORTS.contains(effort))
        {
            self.effort = Some(effort.to_owned());
        }
        if !text.is_empty() || images > 0 {
            self.go_back_to(record["parentUuid"].as_str());
        }
        if text.starts_with("[Request interrupted by user") {
            self.push(Item::Interrupted);
        } else if !text.is_empty() || images > 0 {
            self.push(Item::User { text, images });
        }
    }

    fn read_claude(&mut self, record: &Value) {
        let message = &record["message"];
        if let Some(model) = message["model"]
            .as_str()
            .filter(|model| !model.starts_with('<'))
        {
            self.model = Some(model.to_owned());
            if let Some(effort) = record["effort"].as_str() {
                self.effort = Some(effort.to_owned());
            }
            let usage = &message["usage"];
            let tokens = [
                "input_tokens",
                "cache_creation_input_tokens",
                "cache_read_input_tokens",
            ]
            .iter()
            .filter_map(|key| usage[*key].as_u64())
            .sum::<u64>();
            if tokens > 0 {
                self.context_tokens = Some(tokens);
            }
        }
        for block in message["content"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => {
                    let text = block["text"].as_str().unwrap_or_default().trim();
                    if text.is_empty() {
                        continue;
                    }
                    let text = text.to_owned();
                    if record["isApiErrorMessage"].as_bool() == Some(true) {
                        self.push(Item::Failure { text });
                    } else {
                        self.push(Item::Claude { text });
                        if let Some(id) = record["uuid"].as_str() {
                            let position = self.dropped + self.items.len() - 1;
                            self.answers.insert(position, id.to_owned());
                        }
                    }
                }
                Some("tool_use") => self.start_step(block),
                _ => {}
            }
        }
    }

    fn read_queue(&mut self, record: &Value) {
        match record["operation"].as_str() {
            Some("enqueue") => {
                let text = record["content"].as_str().unwrap_or_default();
                self.queue.push_back(typed_text(text));
            }
            Some("dequeue") | Some("remove") => {
                self.queue.pop_front();
            }
            Some("popAll") => self.queue.clear(),
            _ => {}
        }
    }

    /// After a rewind the next message continues an older record, and the file keeps the branch that
    /// was left.
    fn go_back_to(&mut self, parent: Option<&str>) {
        let Some(end) = parent.and_then(|parent| self.ends.get(parent)).copied() else {
            return;
        };
        let end = end.max(self.dropped);
        self.items.truncate(end - self.dropped);
        self.running.retain(|_, (item, _)| *item < end);
        self.answers.retain(|item, _| *item < end);
    }

    fn push(&mut self, item: Item) {
        self.understood += 1;
        self.items.push_back(item);
    }

    fn start_step(&mut self, block: &Value) {
        let step = Step::from_call(block["name"].as_str().unwrap_or_default(), &block["input"]);
        if !matches!(self.items.back(), Some(Item::Steps(_))) {
            self.push(Item::Steps(Vec::new()));
        }
        let position = self.dropped + self.items.len() - 1;
        if let Some(Item::Steps(steps)) = self.items.back_mut() {
            steps.push(step);
            if let Some(id) = block["id"].as_str() {
                self.running
                    .insert(id.to_owned(), (position, steps.len() - 1));
            }
        }
    }

    fn finish_step(&mut self, id: Option<&str>, failed: bool, record: &Value) {
        let Some((item, step)) = id.and_then(|id| self.running.remove(id)) else {
            return;
        };
        if let Some(Item::Steps(steps)) = item
            .checked_sub(self.dropped)
            .and_then(|index| self.items.get_mut(index))
            && let Some(step) = steps.get_mut(step)
        {
            step.finish(failed, &record["toolUseResult"]);
        }
    }
}

/// `claude-opus-5-6` reads as `Opus 5.6`.
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or_default();
    let mut parts = id.trim_start_matches("claude-").split('-');
    let family = parts.next().unwrap_or_default();
    let version = parts
        .take_while(|part| part.len() <= 2 && part.chars().all(|digit| digit.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(".");
    let mut letters = family.chars();
    let family: String = match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    };
    format!("{family} {version}").trim().to_owned()
}

/// What the person typed, without the blocks that Claude Code adds before it.
pub(crate) fn typed_text(text: &str) -> String {
    let mut rest = text.trim();
    loop {
        if rest.starts_with("<command-name>") || rest.starts_with("<command-message>") {
            return command(rest);
        }
        let Some(tag) = ADDED_BLOCKS.iter().find(|tag| {
            rest.strip_prefix('<')
                .is_some_and(|rest| rest.starts_with(*tag))
        }) else {
            return rest.to_owned();
        };
        let close = format!("</{tag}>");
        match rest.find(&close) {
            Some(end) => rest = rest[end + close.len()..].trim_start(),
            None => return String::new(),
        }
    }
}

fn command(text: &str) -> String {
    let inside = |tag: &str| {
        let start = text.find(&format!("<{tag}>"))? + tag.len() + 2;
        let end = start + text[start..].find(&format!("</{tag}>"))?;
        Some(text[start..end].trim())
    };
    let name = inside("command-name").unwrap_or_default();
    let arguments = inside("command-args").unwrap_or_default();
    format!("{name} {arguments}").trim().to_owned()
}

#[cfg(test)]
#[path = "transcript_tests.rs"]
mod tests;
