use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{DateTime, Local, NaiveDate};
use memchr::memmem;
use serde::{Deserialize, Serialize};

use super::pricing;
use super::report::{Row, Tokens};
use crate::files::{
    Change, Position, folder_name, hash, is_copy, is_transcript, load_copies, project_folders,
    project_name, save_copy, session,
};

/// Model name that Claude Code gives to messages it writes itself, such as errors.
const LOCAL_MODEL: &str = "<synthetic>";
const TITLE: &[u8] = br#"{"type":"custom-title""#;

/// Usage read from the transcripts. A copy stays in `folder`, so only new lines are read each time
/// and what was used is still known after Claude Code deletes an old transcript.
#[derive(Debug)]
pub struct History {
    folder: PathBuf,
    files: BTreeMap<PathBuf, FileUsage>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct FileUsage {
    position: Position,
    folder: Option<PathBuf>,
    /// Whether `folder` is the one that names the project folder of Claude Code.
    launch_folder: bool,
    title: Option<String>,
    /// Starts with a copy of another conversation.
    copied: bool,
    models: Vec<String>,
    requests: Vec<Request>,
}

#[derive(Debug, Deserialize, Serialize)]
struct Request {
    #[serde(rename = "k")]
    key: u64,
    #[serde(rename = "t")]
    seconds: i64,
    #[serde(rename = "m")]
    model: usize,
    #[serde(default, rename = "f", skip_serializing_if = "is_false")]
    fast: bool,
    #[serde(default, rename = "us", skip_serializing_if = "is_false")]
    us_only: bool,
    #[serde(flatten)]
    tokens: Tokens,
}

fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    timestamp: String,
    #[serde(default)]
    session_id: String,
    request_id: Option<String>,
    cwd: Option<PathBuf>,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    id: String,
    #[serde(default)]
    model: String,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
    server_tool_use: Option<ServerTools>,
    speed: Option<String>,
    inference_geo: Option<String>,
}

#[derive(Deserialize)]
struct CacheCreation {
    ephemeral_1h_input_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct ServerTools {
    web_search_requests: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TitleLine {
    custom_title: String,
}

impl History {
    /// Reads the copy kept in `folder`. A damaged part is read again from the transcripts.
    pub fn load(folder: PathBuf) -> Self {
        let files = load_copies::<FileUsage>(&folder)
            .map(|file| (file.position.source.clone(), file))
            .collect();
        Self { folder, files }
    }

    /// Reads what was added to the transcripts since the last time.
    pub fn refresh(&mut self, claude: &Path) -> Result<()> {
        let mut transcripts = Vec::new();
        for project in project_folders(claude)? {
            // One unreadable project must not hide the others.
            list_transcripts(&project, &mut transcripts).ok();
        }
        fs::create_dir_all(&self.folder)?;
        for path in transcripts {
            let file = self.files.entry(path.clone()).or_default();
            let name = project_name(&path, claude);
            if !file.read_new(&path, &name).unwrap_or(false) {
                continue;
            }
            save_copy(&self.folder, &path, file)?;
        }
        Ok(())
    }

    pub fn rows(&self, claude: &Path) -> Vec<Row> {
        let mut files: Vec<&FileUsage> = self
            .files
            .values()
            .filter(|file| file.position.source.starts_with(claude.join("projects")))
            .collect();
        // Claude Code copies a conversation to branch it or to move it to another folder. Its
        // requests count once, for the original or for the place where it went on.
        files.sort_by_key(|file| (file.copied, std::cmp::Reverse(file.position.modified)));

        let mut launch_folders = HashMap::new();
        for file in &files {
            if let Some(folder) = &file.folder {
                let known = launch_folders
                    .entry(project_name(&file.position.source, claude))
                    .or_insert((file.launch_folder, folder));
                if file.launch_folder && !known.0 {
                    *known = (true, folder);
                }
            }
        }

        let titles: HashMap<String, &String> = files
            .iter()
            .filter_map(|file| Some((session(&file.position.source, claude), file.title.as_ref()?)))
            .collect();

        let mut counted = HashSet::new();
        let mut rows = BTreeMap::<(NaiveDate, &Path, String, &str), Row>::new();
        for file in files {
            let Some((_, folder)) =
                launch_folders.get(&project_name(&file.position.source, claude))
            else {
                continue;
            };
            let session = session(&file.position.source, claude);
            for request in &file.requests {
                let (Some(model), Some(time)) = (
                    file.models.get(request.model),
                    DateTime::from_timestamp(request.seconds, 0),
                ) else {
                    continue;
                };
                if !counted.insert(request.key) {
                    continue;
                }
                let day = time.with_timezone(&Local).date_naive();
                let row = rows
                    .entry((day, folder.as_path(), session.clone(), model.as_str()))
                    .or_insert_with(|| Row {
                        claude: claude.to_path_buf(),
                        day,
                        folder: folder.to_path_buf(),
                        session: session.clone(),
                        title: titles.get(&session).map(|title| (*title).clone()),
                        model: model.clone(),
                        requests: 0,
                        tokens: Tokens::default(),
                        cost: Some(0.),
                    });
                row.requests += 1;
                row.tokens += request.tokens;
                row.cost = pricing::cost(model, &request.tokens, request.fast, request.us_only)
                    .and_then(|cost| Some(row.cost? + cost));
            }
        }
        rows.into_values().collect()
    }
}

impl FileUsage {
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
        let mut known: HashMap<u64, usize> = self
            .requests
            .iter()
            .enumerate()
            .map(|(index, request)| (request.key, index))
            .collect();
        let usage = memmem::Finder::new(br#""usage""#);
        let mut position = std::mem::take(&mut self.position);
        let read = position.read(path, |line| {
            if line.starts_with(TITLE) {
                if let Ok(line) = serde_json::from_slice::<TitleLine>(line) {
                    self.title = Some(line.custom_title);
                }
            } else if is_copy(line) {
                self.copied = true;
            } else if usage.find(line).is_some()
                && let Ok(line) = serde_json::from_slice::<Line>(line)
            {
                self.add(line, project_name, &mut known);
            }
        });
        self.position = position;
        read?;
        Ok(true)
    }

    fn add(&mut self, line: Line, project_name: &str, known: &mut HashMap<u64, usize>) {
        let Some(usage) = line.message.usage else {
            return;
        };
        if line.kind != "assistant" || line.message.model == LOCAL_MODEL {
            return;
        }
        let Ok(time) = DateTime::parse_from_rfc3339(&line.timestamp) else {
            return;
        };
        if !self.launch_folder
            && let Some(folder) = line.cwd
        {
            self.launch_folder = folder_name(&folder) == project_name;
            if self.launch_folder || self.folder.is_none() {
                self.folder = Some(folder);
            }
        }

        let id = line.message.id.as_bytes();
        let key = match &line.request_id {
            Some(request) => hash([id, request.as_bytes()]),
            None => hash([id, line.session_id.as_bytes(), line.timestamp.as_bytes()]),
        };
        let written = usage.cache_creation_input_tokens.unwrap_or_default();
        let one_hour = usage
            .cache_creation
            .and_then(|cache| cache.ephemeral_1h_input_tokens)
            .unwrap_or_default()
            .min(written);
        let tokens = Tokens {
            input: usage.input_tokens.unwrap_or_default(),
            output: usage.output_tokens.unwrap_or_default(),
            cache_write_5m: written - one_hour,
            cache_write_1h: one_hour,
            cache_read: usage.cache_read_input_tokens.unwrap_or_default(),
            web_searches: usage
                .server_tool_use
                .and_then(|tools| tools.web_search_requests)
                .unwrap_or_default(),
        };
        // Each block of an answer is a line that repeats the usage of the whole request.
        if let Some(index) = known.get(&key) {
            let request = &mut self.requests[*index];
            if tokens.all() > request.tokens.all() {
                request.tokens = tokens;
            }
            return;
        }
        let model = self
            .models
            .iter()
            .position(|model| *model == line.message.model)
            .unwrap_or_else(|| {
                self.models.push(line.message.model);
                self.models.len() - 1
            });
        known.insert(key, self.requests.len());
        self.requests.push(Request {
            key,
            seconds: time.timestamp(),
            model,
            fast: usage.speed.as_deref() == Some("fast"),
            us_only: usage.inference_geo.as_deref() == Some("us"),
            tokens,
        });
    }
}

fn list_transcripts(folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        // Links are not followed, so a loop of folders cannot trap the search.
        if entry.file_type()?.is_dir() {
            list_transcripts(&path, found)?;
        } else if is_transcript(&path) {
            found.push(path);
        }
    }
    Ok(())
}
