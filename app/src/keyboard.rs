#[cfg(not(test))]
use std::env::var_os;
use std::path::{Path, PathBuf};

use anyhow::Context;
use itertools::Itertools;
use serde::{Deserialize, Serialize};
use vec1::{Vec1, vec1};
use warpui::AppContext;
use warpui::keymap::Keystroke;
#[cfg(not(test))]
use warpui::keymap::Trigger;

/// Environment variable to disable saving keybindings to file (used in integration tests)
pub const DISABLE_SAVE_ENV_VAR: &str = "WARP_TEST_DISABLE_KEYBINDING_SAVE";
const REMOVED_KEYBINDING_SERIALIZATION: &str = "none";

#[derive(PartialEq, Debug)]
/// A type to encapsulate the valid states of a keybinding
/// provided by a user in their keybindings.yaml file
pub enum UserDefinedKeybinding {
    /// Keybinding we can normalize/parse and will be recognized
    Keystrokes(Vec1<Keystroke>),
    /// User chose to remove the keybinding for an action
    Removed,
}

impl UserDefinedKeybinding {
    pub fn keystroke(value: Keystroke) -> Self {
        UserDefinedKeybinding::Keystrokes(vec1![value])
    }
}

const KEYBINDINGS_FILE_NAME: &str = "keybindings.yaml";

/// Load all stored custom keybindings into the UI framework so that they are used
#[cfg(not(test))]
pub fn load_custom_keybindings(app: &mut AppContext) {
    let keybindings = match read_custom_keybindings_from(&keybinding_file_path()) {
        Ok(keybindings) => keybindings,
        Err(e) => {
            log::warn!("Unable to load custom keybindings: {e:#}");
            return;
        }
    };
    for (name, trigger) in keybindings.0 {
        let keybinding_type = UserDefinedKeybinding::try_from(trigger.clone());

        match keybinding_type {
            Ok(UserDefinedKeybinding::Removed) => {
                app.set_custom_trigger(name, Trigger::Empty);
            }
            Ok(UserDefinedKeybinding::Keystrokes(keystrokes)) => {
                app.set_custom_trigger(name, Trigger::Keystrokes(keystrokes.to_vec()));
            }
            Err(e) => {
                log::warn!(
                    "Tried to load an unparsable keybinding of {trigger:?} for action: {name}. error: {e}"
                );
            }
        }
    }
}

/// Write a new custom keybinding to disk
/// using the name of the editable binding and the new keystrokes
/// if keystrokes is UserDefinedKeybinding::Removed
/// we write a special value to disk to save that state
#[cfg(not(test))]
pub fn write_custom_keybinding(name: String, keybinding: UserDefinedKeybinding) {
    // In tests, we don't want to write the actual keybindings file, since that could clobber the
    // user's current settings, so we no-op
    if var_os(DISABLE_SAVE_ENV_VAR).is_some() {
        return;
    }

    update_custom_keybindings(|map| {
        map.0.insert(name, keybinding.into());
    });
}

/// Remove a custom keybinding from disk.
#[cfg(not(test))]
pub fn remove_custom_keybinding<N>(name: N)
where
    N: AsRef<str>,
{
    // In tests, we don't want to write the actual keybindings file, since that could clobber the
    // users current settings, so we no-op
    if var_os(DISABLE_SAVE_ENV_VAR).is_some() {
        return;
    }

    update_custom_keybindings(|map| {
        map.0.remove(name.as_ref());
    });
}

pub fn keybinding_file_path() -> PathBuf {
    warp_core::paths::config_local_dir().join(KEYBINDINGS_FILE_NAME)
}

/// Applies `update` to the custom keybindings stored on disk and saves the result.
#[cfg(not(test))]
// Allow unused variables when no local filesystem exists as the arg is unused.
#[cfg_attr(not(feature = "local_fs"), allow(unused_variables))]
fn update_custom_keybindings(update: impl FnOnce(&mut CustomKeybindings)) {
    cfg_if::cfg_if! {
        if #[cfg(feature = "local_fs")] {
            if let Err(e) = update_custom_keybindings_file(&keybinding_file_path(), update) {
                log::error!("Custom keybindings were not saved: {e:#}");
            }
        } else {
            log::warn!("TODO(wasm): need to implement keybindings support");
        }
    }
}

/// Reads the keybindings file at `path`, applies `update`, and writes the result back.
///
/// Returns an error without touching the file when it exists but cannot be read or parsed. Before
/// rewriting an existing file, a copy is kept at [`backup_path`].
#[cfg(any(test, feature = "local_fs"))]
fn update_custom_keybindings_file(
    path: &Path,
    update: impl FnOnce(&mut CustomKeybindings),
) -> anyhow::Result<()> {
    // Refusing to write here is what keeps a hand-edited file with a syntax error from being
    // replaced by a file containing only the newly edited binding.
    let mut map = read_custom_keybindings_from(path)?;
    update(&mut map);
    // Serialize before touching the file so a serialization failure can't truncate it.
    let serialized =
        serde_yaml::to_string(&map).context("Unable to serialize custom keybindings")?;

    if path.exists() {
        let backup = backup_path(path);
        if let Err(e) = std::fs::copy(path, &backup) {
            log::warn!(
                "Unable to back up custom keybindings to {}: {e}",
                backup.display()
            );
        }
    } else if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Unable to create {}", parent.display()))?;
    }

    std::fs::write(path, serialized)
        .with_context(|| format!("Unable to write custom keybindings to {}", path.display()))
}

/// The path at which the previous contents of the keybindings file at `path` are kept.
#[cfg(any(test, feature = "local_fs"))]
fn backup_path(path: &Path) -> PathBuf {
    let mut backup = path.as_os_str().to_owned();
    backup.push(".bak");
    PathBuf::from(backup)
}

/// Read the stored custom keybindings at `path` into a map of Editable Binding Name -> Trigger.
///
/// A missing file, or one without any YAML content, yields an empty map. Returns an error if the
/// file exists but can't be read or deserialized.
fn read_custom_keybindings_from(path: &Path) -> anyhow::Result<CustomKeybindings> {
    let contents = match std::fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CustomKeybindings::default());
        }
        Err(e) => {
            return Err(anyhow::Error::new(e).context(format!("Unable to read {}", path.display())));
        }
    };

    // serde_yaml rejects documents without content instead of treating them as an empty map.
    if has_no_yaml_content(&contents) {
        return Ok(CustomKeybindings::default());
    }

    serde_yaml::from_str(&contents).with_context(|| {
        format!(
            "Unable to deserialize stored keybindings in {}",
            path.display()
        )
    })
}

fn has_no_yaml_content(contents: &str) -> bool {
    contents
        .lines()
        .map(str::trim)
        .all(|line| line.is_empty() || line.starts_with('#') || line == "---" || line == "...")
}

// For tests, we don't want to read or write from the filesystem.
//
// Unit tests are run with #[cfg(test)] enabled, so we can define custom no-op implementations
#[cfg(test)]
pub fn load_custom_keybindings(_: &mut AppContext) {}
#[cfg(test)]
pub fn write_custom_keybinding(_: String, _: UserDefinedKeybinding) {}
#[cfg(test)]
pub fn remove_custom_keybinding<N>(_: N)
where
    N: AsRef<str>,
{
}

/// Struct that represents the full custom keybindings file for (de-)serialization
///
/// The file format is a top-level YAML map of (Editable Binding Name) -> Keybinding
/// Since many of the editable bindings have a `:` character in their name, the name will need to
/// be quoted in most cases.
/// The format of the keybinding is the normalized version that we use internally, with multiple
/// keystrokes separated by whitespace, if necessary.
///
/// For example:
/// ---
/// "editor:delete_all_left": cmd-shift-A
/// "editor:delete_all_right": cmd-shift-D escape
#[derive(Serialize, Deserialize, Default)]
struct CustomKeybindings(std::collections::HashMap<String, PersistedTrigger>);

/// The normalized version of a keystroke or series of keystrokes that is written into the
/// keybindings file. If there are multiple keystrokes, each is separated by a space
#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
struct PersistedTrigger(String);

impl From<UserDefinedKeybinding> for PersistedTrigger {
    fn from(keybinding: UserDefinedKeybinding) -> Self {
        match keybinding {
            UserDefinedKeybinding::Keystrokes(keystrokes) => {
                PersistedTrigger(keystrokes.iter().map(Keystroke::normalized).join(" "))
            }
            UserDefinedKeybinding::Removed => {
                PersistedTrigger(REMOVED_KEYBINDING_SERIALIZATION.to_string())
            }
        }
    }
}

impl TryFrom<PersistedTrigger> for UserDefinedKeybinding {
    type Error = anyhow::Error;
    fn try_from(trigger: PersistedTrigger) -> anyhow::Result<Self> {
        if trigger.0 == REMOVED_KEYBINDING_SERIALIZATION {
            return Ok(UserDefinedKeybinding::Removed);
        }

        let mut keystrokes: Vec<Keystroke> = Vec::new();

        for keystroke in trigger.0.split_whitespace() {
            let parsed_keystroke: Keystroke = Keystroke::parse(keystroke).context(format!(
                "Failed to parse keystroke \"{}\" in trigger \"{}\"",
                keystroke, trigger.0,
            ))?;
            keystrokes.push(parsed_keystroke);
        }

        let parsed_keystrokes: Vec1<Keystroke> = Vec1::try_from(keystrokes).context(format!(
            "No valid keystrokes were found in trigger: {}",
            trigger.0
        ))?;

        Ok(UserDefinedKeybinding::Keystrokes(parsed_keystrokes))
    }
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
