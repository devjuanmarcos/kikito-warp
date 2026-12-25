use std::io::Write as _;
use std::path::Path;

use super::{GitError, LocalGitService, operations};

const MAX_FILES: usize = 50;
const MAX_BYTES: u64 = 2 * 1024 * 1024;

/// One stretch between conflict markers, with each side's lines as they are in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictBlock {
    /// Line of the opening marker, starting at 1.
    pub line: usize,
    pub ours_name: String,
    pub theirs_name: String,
    pub ours: String,
    pub theirs: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileConflict {
    pub path: String,
    /// `None` when the file can only be taken whole: binary, too large, or deleted on one side.
    pub blocks: Option<Vec<ConflictBlock>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Ours,
    Theirs,
    Both,
}

struct Located {
    block: ConflictBlock,
    range: std::ops::Range<usize>,
}

pub(crate) fn read_conflicts(
    repository: &Path,
    conflicted: &[super::ChangedFile],
) -> Vec<FileConflict> {
    conflicted
        .iter()
        .take(MAX_FILES)
        .map(|file| FileConflict {
            path: file.path.clone(),
            blocks: read_text(&repository.join(&file.path))
                // Whoever deleted the file left nothing to choose inside of it.
                .filter(|_| file.index_status != 'D' && file.worktree_status != 'D')
                .and_then(|text| locate(&text))
                .map(|located| located.into_iter().map(|entry| entry.block).collect()),
        })
        .collect()
}

/// Replaces one block in the file with the chosen side, leaving everything else as it is.
pub(crate) async fn resolve_block(
    repository: &Path,
    path: &Path,
    block: &ConflictBlock,
    choice: ConflictChoice,
) -> Result<(), GitError> {
    operations::validate_path(path)?;
    let service = LocalGitService::open(repository).await?;
    let file = service.root().join(path);
    let text = read_text(&file).ok_or(GitError::ConflictChanged)?;
    let resolved = resolve_text(&text, block, choice).ok_or(GitError::ConflictChanged)?;
    write(&file, &resolved).map_err(|_| GitError::ConflictNotWritten)
}

fn resolve_text(text: &str, block: &ConflictBlock, choice: ConflictChoice) -> Option<String> {
    let found = locate(text)?
        .into_iter()
        .find(|entry| entry.block == *block)?;
    let mut resolved = text[..found.range.start].to_owned();
    match choice {
        ConflictChoice::Ours => resolved.push_str(&block.ours),
        ConflictChoice::Theirs => resolved.push_str(&block.theirs),
        ConflictChoice::Both => {
            resolved.push_str(&block.ours);
            resolved.push_str(&block.theirs);
        }
    }
    resolved.push_str(&text[found.range.end..]);
    Some(resolved)
}

fn read_text(file: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(file).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return None;
    }
    let text = String::from_utf8(std::fs::read(file).ok()?).ok()?;
    (!text.contains('\0')).then_some(text)
}

/// Goes through a sibling file, so a full disk never leaves the original half written.
fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    temporary.write_all(text.as_bytes())?;
    temporary
        .as_file()
        .set_permissions(std::fs::metadata(file)?.permissions())?;
    temporary.persist(file)?;
    Ok(())
}

/// `None` when the markers don't pair up, as in a file someone is halfway through editing.
fn locate(text: &str) -> Option<Vec<Located>> {
    enum Side {
        Outside,
        Ours,
        Base,
        Theirs,
    }
    let mut side = Side::Outside;
    let mut found = Vec::new();
    let mut start = 0;
    let mut offset = 0;
    let mut block = empty_block();
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let content = line.trim_end_matches(['\n', '\r']);
        let end = offset + line.len();
        match side {
            Side::Outside => {
                if let Some(name) = marker(content, '<') {
                    start = offset;
                    block = ConflictBlock {
                        line: index + 1,
                        ours_name: name.to_owned(),
                        ..empty_block()
                    };
                    side = Side::Ours;
                }
            }
            Side::Ours | Side::Base if content == "=======" => side = Side::Theirs,
            Side::Ours if marker(content, '|').is_some() => side = Side::Base,
            Side::Ours => block.ours.push_str(line),
            Side::Base => {}
            Side::Theirs => match marker(content, '>') {
                Some(name) => {
                    block.theirs_name = name.to_owned();
                    found.push(Located {
                        block: std::mem::replace(&mut block, empty_block()),
                        range: start..end,
                    });
                    side = Side::Outside;
                }
                None => block.theirs.push_str(line),
            },
        }
        offset = end;
    }
    matches!(side, Side::Outside).then_some(found)
}

fn empty_block() -> ConflictBlock {
    ConflictBlock {
        line: 0,
        ours_name: String::new(),
        theirs_name: String::new(),
        ours: String::new(),
        theirs: String::new(),
    }
}

/// The name after a marker of seven `symbol`s.
fn marker(line: &str, symbol: char) -> Option<&str> {
    let rest = line.trim_start_matches(symbol);
    if line.len() - rest.len() != 7 {
        return None;
    }
    if rest.is_empty() {
        Some(rest)
    } else {
        rest.strip_prefix(' ')
    }
}

#[cfg(test)]
#[path = "conflict_blocks_tests.rs"]
mod tests;
