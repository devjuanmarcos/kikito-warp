//! Starts a new conversation from an old answer. The original stays as it is.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use memchr::memmem;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::files::{folder_name, project_name};
use crate::session::transcript_path;

const TITLE: &[u8] = br#"{"type":"custom-title""#;

/// A conversation ready to be resumed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fork {
    pub session: String,
    /// Where it has to be resumed.
    pub folder: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    subtype: Option<String>,
    cwd: Option<PathBuf>,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_meta: bool,
    message: Option<Message>,
    attachment: Option<Attachment>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    content: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    #[serde(rename = "type")]
    kind: String,
    command_mode: Option<String>,
}

/// What a record does to the turn it is in.
enum Effect {
    None,
    /// Part of the answer. Claude Code can only continue after every tool gave its result.
    Answer,
    /// The person or a notice starts another turn, or older messages leave the context.
    NextTurn,
}

/// Copies the conversation up to the end of the answer that has the record `answer`.
pub fn fork(claude: &Path, session: &str, answer: &str) -> Result<Fork> {
    let source = transcript_path(claude, session).context("não achei o arquivo da conversa")?;
    let id = Uuid::new_v4().to_string();
    let target = source.with_file_name(format!("{id}.jsonl"));
    let temporary = source.with_file_name(format!("{id}.tmp"));
    let project = project_name(&source, claude);
    let folder = copy(&source, &temporary, session, &id, answer, &project).and_then(|folder| {
        fs::rename(&temporary, &target)?;
        Ok(folder)
    });
    if folder.is_err() {
        fs::remove_file(&temporary).ok();
    }
    Ok(Fork {
        session: id,
        folder: folder?,
    })
}

fn copy(
    source: &Path,
    target: &Path,
    session: &str,
    id: &str,
    answer: &str,
    project: &str,
) -> Result<PathBuf> {
    let mut reader = BufReader::with_capacity(1 << 20, File::open(source)?);
    let mut writer = BufWriter::with_capacity(1 << 20, File::create_new(target)?);
    let origin = json!({
        "v": 1,
        "sessionId": id,
        "sessions": [{ "type": "claude_code_session", "id": session, "via": "fork" }],
    })
    .to_string();
    // Claude Code and Kikito recognize the record by its first key.
    let origin = format!(r#"{{"type":"derived-from",{}"#, &origin[1..]);
    writeln!(writer, "{origin}")?;
    let mut written = origin.len() as u64 + 1;

    let old_session = memmem::Finder::new(br#""sessionId":""#);
    let mut open_tools = HashSet::new();
    let mut found = false;
    let mut end = None;
    let mut folder = None;
    let mut launch_folder = false;
    let mut title = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        reader.read_until(b'\n', &mut line)?;
        // The last line may still be being written.
        if line.last() != Some(&b'\n') {
            break;
        }
        if line.starts_with(TITLE) {
            title = serde_json::from_slice::<Value>(&line)
                .ok()
                .and_then(|line| line["customTitle"].as_str().map(str::to_owned))
                .or(title);
            continue;
        }
        let Ok(record) = serde_json::from_slice::<Record>(&line) else {
            continue;
        };
        // Everything else is bookkeeping of the original, such as its cost.
        let Some(uuid) = record.uuid.as_deref() else {
            continue;
        };
        found |= uuid == answer;
        if !launch_folder && let Some(cwd) = &record.cwd {
            launch_folder = folder_name(cwd) == project;
            if launch_folder || folder.is_none() {
                folder = Some(cwd.clone());
            }
        }
        let effect = effect(&record, &mut open_tools);
        if found && matches!(effect, Effect::NextTurn) {
            break;
        }
        written += write_renamed(&mut writer, &line, &old_session, session, id)?;
        if found && matches!(effect, Effect::Answer) && open_tools.is_empty() {
            end = Some(written);
        }
    }
    if !found {
        bail!("esta resposta não está mais no arquivo da conversa");
    }
    let end = end.context("o Claude ainda está trabalhando nesta resposta")?;
    let mut target = writer.into_inner().map_err(|error| error.into_error())?;
    target.set_len(end)?;
    target.seek(SeekFrom::Start(end))?;
    if let Some(title) = title {
        let title = json!(format!("{title} (continuação)"));
        writeln!(
            target,
            r#"{{"type":"custom-title","customTitle":{title},"sessionId":"{id}"}}"#
        )?;
    }
    folder.context("a conversa não diz em que pasta começou")
}

fn effect(record: &Record, open_tools: &mut HashSet<String>) -> Effect {
    if record.is_sidechain {
        return Effect::None;
    }
    let blocks = || {
        record
            .message
            .iter()
            .filter_map(|message| message.content.as_array())
            .flatten()
    };
    match record.kind.as_str() {
        "assistant" => {
            open_tools.extend(
                blocks()
                    .filter(|block| block["type"] == "tool_use")
                    .filter_map(|block| block["id"].as_str().map(str::to_owned)),
            );
            Effect::Answer
        }
        "user" => {
            let mut has_result = false;
            for block in blocks().filter(|block| block["type"] == "tool_result") {
                has_result = true;
                if let Some(id) = block["tool_use_id"].as_str() {
                    open_tools.remove(id);
                }
            }
            if has_result {
                Effect::Answer
            } else if record.is_meta {
                Effect::None
            } else {
                // An interrupted turn leaves tools without a result.
                open_tools.clear();
                Effect::NextTurn
            }
        }
        "system" if record.subtype.as_deref() == Some("compact_boundary") => Effect::NextTurn,
        "attachment" => match &record.attachment {
            Some(attachment)
                if attachment.kind == "queued_command"
                    && attachment.command_mode.as_deref() == Some("prompt") =>
            {
                Effect::NextTurn
            }
            Some(_) | None => Effect::None,
        },
        _ => Effect::None,
    }
}

/// Writes the line with the id of the new conversation in the place of the old one.
fn write_renamed(
    writer: &mut impl Write,
    line: &[u8],
    key: &memmem::Finder<'_>,
    old: &str,
    new: &str,
) -> Result<u64> {
    let mut length = 0;
    let mut rest = line;
    while let Some(start) = key.find(rest) {
        let (before, value) = rest.split_at(start + key.needle().len());
        writer.write_all(before)?;
        length += before.len();
        rest = value;
        if let Some(after) = value.strip_prefix(old.as_bytes())
            && after.first() == Some(&b'"')
        {
            writer.write_all(new.as_bytes())?;
            length += new.len();
            rest = after;
        }
    }
    writer.write_all(rest)?;
    Ok((length + rest.len()) as u64)
}

#[cfg(test)]
#[path = "fork_tests.rs"]
mod tests;
