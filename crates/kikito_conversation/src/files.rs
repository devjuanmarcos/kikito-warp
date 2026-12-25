//! Reads only what is new in the transcripts and keeps on disk a copy of what was taken from them.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context as _, Result};
use memchr::memmem;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const START_LENGTH: usize = 64;

/// How far a transcript was read.
#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct Position {
    pub(crate) source: PathBuf,
    size: u64,
    /// Milliseconds since 1970.
    pub(crate) modified: u64,
    /// End of the last complete line read.
    read_to: u64,
    /// Hash of the first bytes, to notice a file written again from scratch.
    start: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    Nothing,
    Added,
    /// What was taken from the file before is no longer valid.
    Rewritten,
}

impl Position {
    pub(crate) fn change(&mut self, path: &Path) -> Result<Change> {
        let metadata = fs::metadata(path)?;
        if self.size == metadata.len() && self.modified == modified(&metadata)? {
            return Ok(Change::Nothing);
        }
        let mut start = Vec::with_capacity(START_LENGTH);
        File::open(path)?
            .take(START_LENGTH as u64)
            .read_to_end(&mut start)?;
        let start = hash([start.as_slice()]);
        if self.start == start && metadata.len() >= self.read_to {
            return Ok(Change::Added);
        }
        *self = Self {
            source: path.to_path_buf(),
            start,
            ..Self::default()
        };
        Ok(Change::Rewritten)
    }

    /// Gives each complete line added since the last time.
    pub(crate) fn read(&mut self, path: &Path, mut each: impl FnMut(&[u8])) -> Result<()> {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        file.seek(SeekFrom::Start(self.read_to))?;
        let mut reader = BufReader::with_capacity(1 << 20, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            let length = reader.read_until(b'\n', &mut line)?;
            // The last line may still be being written.
            if line.last() != Some(&b'\n') {
                break;
            }
            self.read_to += length as u64;
            each(&line);
        }
        self.size = metadata.len();
        self.modified = modified(&metadata)?;
        Ok(())
    }
}

fn modified(metadata: &fs::Metadata) -> Result<u64> {
    Ok(metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| {
            u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
        }))
}

/// The copies kept in `folder`. A damaged one is left out.
pub(crate) fn load_copies<T: DeserializeOwned>(folder: &Path) -> impl Iterator<Item = T> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| fs::read(entry.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
}

pub(crate) fn copy_path(folder: &Path, transcript: &Path) -> PathBuf {
    let name = hash([transcript.as_os_str().as_encoded_bytes()]);
    folder.join(format!("{name:016x}.json"))
}

pub(crate) fn save_copy(folder: &Path, transcript: &Path, copy: &impl Serialize) -> Result<()> {
    let path = copy_path(folder, transcript);
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&temporary, serde_json::to_vec(copy)?)?;
    fs::rename(&temporary, &path).context("não consegui guardar o que li das conversas")
}

/// The folders of the projects of Claude Code.
pub(crate) fn project_folders(claude: &Path) -> Result<Vec<PathBuf>> {
    match fs::read_dir(claude.join("projects")) {
        Ok(entries) => Ok(entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).context("não consegui ler as conversas do Claude Code"),
    }
}

pub(crate) fn is_transcript(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "jsonl")
}

/// Whether the line says that the conversation was copied from another one. Claude Code also writes
/// this record in the conversations that another one started, which copy nothing.
pub(crate) fn is_copy(line: &[u8]) -> bool {
    line.starts_with(br#"{"type":"derived-from""#)
        && memmem::find(line, br#""via":"fork""#).is_some()
}

/// Name of the folder that Claude Code gives to the project of a transcript.
pub(crate) fn project_name(transcript: &Path, claude: &Path) -> String {
    part(transcript, claude, 0)
}

/// The agents of a conversation write in a folder named after it.
pub(crate) fn session(transcript: &Path, claude: &Path) -> String {
    let name = part(transcript, claude, 1);
    name.strip_suffix(".jsonl").unwrap_or(&name).to_owned()
}

fn part(transcript: &Path, claude: &Path, index: usize) -> String {
    transcript
        .strip_prefix(claude.join("projects"))
        .ok()
        .and_then(|path| path.components().nth(index))
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// How Claude Code names the folder of the conversations started in `folder`.
pub(crate) fn folder_name(folder: &Path) -> String {
    folder
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

/// FNV-1a. The results are kept on disk, and the hashers of the standard library may change.
pub(crate) fn hash<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.iter().chain(&[0]) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}
