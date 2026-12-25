//! Searches what was said in every conversation kept by Claude Code.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{DateTime, Local};
use memchr::memmem;
use serde::{Deserialize, Serialize};

use crate::files::{
    Change, Position, copy_path, folder_name, hash, is_copy, is_transcript, load_copies,
    project_folders, project_name, save_copy, session,
};
use crate::session::is_session_id;
use crate::transcript::typed_text;

const TITLE: &[u8] = br#"{"type":"custom-title""#;
const EXCERPT_BEFORE: usize = 50;
const EXCERPT_LENGTH: usize = 220;
const EXCERPTS: usize = 3;
const NAME_LENGTH: usize = 90;

/// The text of the conversations. A copy stays in `folder`, so only new lines are read each time.
#[derive(Debug)]
pub struct Archive {
    folder: PathBuf,
    files: BTreeMap<PathBuf, Talk>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Talk {
    position: Position,
    folder: Option<PathBuf>,
    /// Whether `folder` is the one that names the project folder of Claude Code.
    launch_folder: bool,
    title: Option<String>,
    /// Starts with a copy of another conversation.
    copied: bool,
    messages: Vec<Message>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Message {
    #[serde(rename = "k")]
    key: u64,
    #[serde(rename = "s")]
    seconds: i64,
    #[serde(rename = "a")]
    author: Author,
    #[serde(rename = "t")]
    text: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Author {
    Person,
    Claude,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Excerpt {
    pub author: Author,
    pub text: String,
    /// Positions, in characters, of what was searched for.
    pub marks: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Settings folder of the account that has the conversation.
    pub claude: PathBuf,
    pub session: String,
    /// Where the conversation has to be reopened.
    pub folder: PathBuf,
    /// The title, or the first thing the person asked.
    pub name: String,
    /// When the last message that matches was written.
    pub time: DateTime<Local>,
    /// How many messages match.
    pub matches: usize,
    /// The last messages that match, newest first.
    pub excerpts: Vec<Excerpt>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    /// Newest first.
    pub conversations: Vec<Found>,
    /// How many conversations match, shown or not.
    pub total: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    uuid: String,
    #[serde(default)]
    timestamp: String,
    cwd: Option<PathBuf>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_compact_summary: bool,
    #[serde(default)]
    is_api_error_message: bool,
    origin: Option<Origin>,
    message: Option<LineMessage>,
    attachment: Option<Attachment>,
}

/// What the person typed while Claude was working comes as an attachment.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    #[serde(rename = "type")]
    kind: String,
    command_mode: Option<String>,
    prompt: Option<Content>,
    origin: Option<Origin>,
}

#[derive(Deserialize)]
struct Origin {
    kind: Option<String>,
}

#[derive(Deserialize)]
struct LineMessage {
    content: Content,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

impl Content {
    fn text(self) -> String {
        match self {
            Self::Text(text) => text,
            Self::Blocks(blocks) => blocks
                .into_iter()
                .filter(|block| block.kind == "text")
                .filter_map(|block| block.text)
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TitleLine {
    custom_title: String,
}

impl Archive {
    /// Reads the copy kept in `folder`. A damaged part is read again from the transcripts.
    pub fn load(folder: PathBuf) -> Self {
        let files = load_copies::<Talk>(&folder)
            .map(|talk| (talk.position.source.clone(), talk))
            .collect();
        Self { folder, files }
    }

    /// Reads what was added to the transcripts since the last time, and forgets the ones that
    /// Claude Code deleted, which cannot be reopened.
    pub fn refresh(&mut self, claude: &Path) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        for project in project_folders(claude)? {
            // One unreadable project must not hide the others.
            let Ok(entries) = fs::read_dir(project) else {
                continue;
            };
            for path in entries.flatten().map(|entry| entry.path()) {
                if !is_transcript(&path) || !path.is_file() {
                    continue;
                }
                let talk = self.files.entry(path.clone()).or_default();
                if talk
                    .read_new(&path, &project_name(&path, claude))
                    .unwrap_or(false)
                {
                    save_copy(&self.folder, &path, talk)?;
                }
            }
        }
        let gone: Vec<PathBuf> = self
            .files
            .keys()
            .filter(|path| !path.exists())
            .cloned()
            .collect();
        for path in gone {
            self.files.remove(&path);
            remove_copy(&self.folder, &path)?;
        }
        Ok(())
    }

    /// The conversations with a message that has every word of `query`, in any order and with or
    /// without accents. An empty query gives the latest conversations.
    pub fn search(
        &self,
        claude: &Path,
        query: &str,
        limit: usize,
        is_wanted: impl Fn(&Path) -> bool,
    ) -> Results {
        let words: Vec<String> = query.split_whitespace().map(fold).collect();
        let phrase = words.join(" ");
        let mut talks: Vec<(String, &Talk)> = self
            .files
            .iter()
            .filter(|(path, _)| path.starts_with(claude.join("projects")))
            .map(|(path, talk)| (session(path, claude), talk))
            .filter(|(session, _)| is_session_id(session))
            .collect();
        // Claude Code copies a conversation to branch it or to move it to another folder. A copied
        // message counts once, for the original or for the place where it went on.
        talks.sort_by_key(|(_, talk)| (talk.copied, std::cmp::Reverse(talk.position.modified)));

        let mut seen = HashSet::new();
        let mut open = HashMap::<String, (&Talk, Vec<&Message>)>::new();
        for (session, talk) in talks {
            let (_, matching) = open.entry(session).or_insert((talk, Vec::new()));
            let title = talk.title.as_deref().map(fold).unwrap_or_default();
            let by_title = words.iter().all(|word| title.contains(word.as_str()));
            for message in &talk.messages {
                if !seen.insert(message.key) {
                    continue;
                }
                // The name of a conversation finds it even when no message has the words.
                if by_title || has_all(&message.text, &words) {
                    matching.push(message);
                }
            }
        }

        let mut conversations: Vec<Found> = open
            .into_iter()
            .filter_map(|(session, (talk, mut messages))| {
                let folder = talk.folder.clone()?;
                if !is_wanted(&folder) {
                    return None;
                }
                messages.sort_by_key(|message| std::cmp::Reverse(message.seconds));
                let time = DateTime::from_timestamp(messages.first()?.seconds, 0)?;
                let with_words = messages
                    .iter()
                    .filter(|message| has_all(&message.text, &words));
                let matches = with_words.clone().count();
                let shown = if words.is_empty() { 1 } else { EXCERPTS };
                Some(Found {
                    claude: claude.to_path_buf(),
                    session,
                    folder,
                    name: talk.name(),
                    time: time.with_timezone(&Local),
                    matches,
                    excerpts: with_words
                        .take(shown)
                        .map(|message| excerpt(message, &words, &phrase))
                        .collect(),
                })
            })
            .collect();
        let total = conversations.len();
        newest_first(&mut conversations, limit);
        Results {
            conversations,
            total,
        }
    }
}

impl Results {
    /// Puts together what was found in several accounts.
    pub fn join(parts: impl IntoIterator<Item = Self>, limit: usize) -> Self {
        let mut joined = Self::default();
        for part in parts {
            joined.total += part.total;
            joined.conversations.extend(part.conversations);
        }
        newest_first(&mut joined.conversations, limit);
        joined
    }
}

fn newest_first(conversations: &mut Vec<Found>, limit: usize) {
    conversations.sort_by(|left, right| {
        right
            .time
            .cmp(&left.time)
            .then_with(|| left.session.cmp(&right.session))
    });
    conversations.truncate(limit);
}

fn remove_copy(folder: &Path, transcript: &Path) -> Result<()> {
    match fs::remove_file(copy_path(folder, transcript)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
        Ok(()) | Err(_) => Ok(()),
    }
}

impl Talk {
    /// Tells whether there was something new.
    fn read_new(&mut self, path: &Path, project_name: &str) -> Result<bool> {
        match self.position.change(path)? {
            Change::Nothing => return Ok(false),
            Change::Added => {}
            Change::Rewritten => {
                *self = Self {
                    position: std::mem::take(&mut self.position),
                    ..Self::default()
                };
            }
        }
        let spoken = [&br#""message":"#[..], br#""queued_command""#].map(memmem::Finder::new);
        let mut position = std::mem::take(&mut self.position);
        let read = position.read(path, |line| {
            if line.starts_with(TITLE) {
                if let Ok(line) = serde_json::from_slice::<TitleLine>(line) {
                    self.title = Some(line.custom_title);
                }
            } else if is_copy(line) {
                self.copied = true;
            } else if spoken.iter().any(|mark| mark.find(line).is_some())
                && let Ok(line) = serde_json::from_slice::<Line>(line)
            {
                self.add(line, project_name);
            }
        });
        self.position = position;
        read?;
        Ok(true)
    }

    fn add(&mut self, line: Line, project_name: &str) {
        if !self.launch_folder
            && let Some(folder) = line.cwd
        {
            self.launch_folder = folder_name(&folder) == project_name;
            if self.launch_folder || self.folder.is_none() {
                self.folder = Some(folder);
            }
        }
        if line.is_sidechain || line.is_meta || line.is_compact_summary || line.is_api_error_message
        {
            return;
        }
        let (author, content, origin) = match (line.kind.as_str(), line.message, line.attachment) {
            ("user", Some(message), _) => (Author::Person, message.content, line.origin),
            ("assistant", Some(message), _) => (Author::Claude, message.content, None),
            ("attachment", _, Some(attachment))
                if attachment.kind == "queued_command"
                    && attachment.command_mode.as_deref() == Some("prompt") =>
            {
                let Some(prompt) = attachment.prompt else {
                    return;
                };
                (Author::Person, prompt, attachment.origin)
            }
            _ => return,
        };
        let text = content.text();
        let text = match author {
            Author::Person => {
                let from_person = origin
                    .and_then(|origin| origin.kind)
                    .is_none_or(|kind| kind == "human");
                let text = typed_text(&text);
                if !from_person || text.starts_with("[Request interrupted by user") {
                    return;
                }
                text
            }
            Author::Claude => text.trim().to_owned(),
        };
        let Ok(time) = DateTime::parse_from_rfc3339(&line.timestamp) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        self.messages.push(Message {
            key: hash([line.uuid.as_bytes(), line.timestamp.as_bytes()]),
            seconds: time.timestamp(),
            author,
            text,
        });
    }

    fn name(&self) -> String {
        if let Some(title) = &self.title {
            return title.clone();
        }
        let asked = self
            .messages
            .iter()
            .find(|message| message.author == Author::Person && !message.text.starts_with('/'))
            .or(self.messages.first());
        let text = asked.map(|message| one_line(&message.text));
        match text {
            Some(text) if text.len() > NAME_LENGTH => {
                text[..NAME_LENGTH].iter().chain(&['…']).collect()
            }
            Some(text) => text.into_iter().collect(),
            None => "Conversa sem título".to_owned(),
        }
    }
}

fn has_all(text: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let text = fold(text);
    words.iter().all(|word| text.contains(word.as_str()))
}

fn excerpt(message: &Message, words: &[String], phrase: &str) -> Excerpt {
    let text = match message.author {
        Author::Person => one_line(&message.text),
        Author::Claude => one_line(&without_markup(&message.text)),
    };
    let folded: Vec<char> = text.iter().copied().map(fold_character).collect();
    let first = std::iter::once(phrase)
        .chain(words.iter().map(String::as_str))
        .find_map(|wanted| positions(&folded, wanted).next())
        .unwrap_or_default();
    let mut start = first.saturating_sub(EXCERPT_BEFORE);
    // Does not start in the middle of a word.
    if start > 0 {
        start = (start..first)
            .find(|index| text[*index] == ' ')
            .map_or(start, |space| space + 1);
    }
    let end = (start + EXCERPT_LENGTH).min(text.len());
    let cut_before = usize::from(start > 0);
    let mut marks: Vec<usize> = words
        .iter()
        .flat_map(|word| {
            let length = word.chars().count();
            positions(&folded[start..end], word).flat_map(move |found| found..found + length)
        })
        .map(|mark| mark + cut_before)
        .collect();
    marks.sort_unstable();
    marks.dedup();
    let mut shown = String::new();
    if start > 0 {
        shown.push('…');
    }
    shown.extend(&text[start..end]);
    if end < text.len() {
        shown.push('…');
    }
    Excerpt {
        author: message.author,
        text: shown,
        marks,
    }
}

fn positions<'a>(text: &'a [char], wanted: &str) -> impl Iterator<Item = usize> + 'a {
    let wanted: Vec<char> = wanted.chars().collect();
    let last = if wanted.is_empty() {
        0
    } else {
        (text.len() + 1).saturating_sub(wanted.len())
    };
    (0..last).filter(move |index| text[*index..].starts_with(&wanted))
}

/// Drops the Markdown that only makes sense once drawn: headings, bold, code marks and link targets.
fn without_markup(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for line in text.lines() {
        let heading = line.trim_start_matches('#');
        let mut rest = if heading.starts_with(' ') {
            heading
        } else {
            line
        };
        while let Some(found) = rest.find(['*', '`', '[']) {
            plain.push_str(&rest[..found]);
            rest = &rest[found..];
            let link = rest.strip_prefix('[').and_then(|label| {
                let (label, target) = label.split_once("](")?;
                let (_, after) = target.split_once(')')?;
                (!label.contains('[')).then_some((label, after))
            });
            if let Some((label, after)) = link {
                plain.push_str(&label.replace('`', ""));
                rest = after;
            } else if let Some(after) = rest.strip_prefix("**") {
                rest = after;
            } else if let Some(after) = rest.strip_prefix('`') {
                rest = after;
            } else {
                plain.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
        plain.push_str(rest);
        plain.push('\n');
    }
    plain
}

fn one_line(text: &str) -> Vec<char> {
    let mut line = Vec::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.extend(word.chars());
    }
    line
}

fn fold(text: &str) -> String {
    text.chars().map(fold_character).collect()
}

/// Lower case without accents. One character always gives one, so positions stay the same.
fn fold_character(character: char) -> char {
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    match character.to_lowercase().next().unwrap_or(character) {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
