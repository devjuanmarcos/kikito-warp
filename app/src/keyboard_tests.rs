use std::fs;

use anyhow::{Ok, Result};
use tempfile::tempdir;
use vec1::vec1;
use warpui::keymap::Keystroke;

use crate::keyboard::{
    PersistedTrigger, REMOVED_KEYBINDING_SERIALIZATION, UserDefinedKeybinding, backup_path,
    read_custom_keybindings_from, update_custom_keybindings_file,
};

#[test]
fn test_short_user_defined_keybinding_to_persisted_trigger() {
    let keystroke = Keystroke::parse("ctrl-p").unwrap();
    let keybinding = UserDefinedKeybinding::Keystrokes(vec1![keystroke]);
    let persisted_trigger: PersistedTrigger = keybinding.into();

    assert_eq!(persisted_trigger, PersistedTrigger("ctrl-p".to_string()));
}

#[test]
fn test_long_user_defined_keybinding_to_persisted_trigger() {
    let keystroke = Keystroke::parse("ctrl-p").unwrap();
    let other_keystroke = Keystroke::parse("1").unwrap();

    let keybinding = UserDefinedKeybinding::Keystrokes(vec1![keystroke, other_keystroke]);
    let persisted_trigger: PersistedTrigger = keybinding.into();

    assert_eq!(persisted_trigger, PersistedTrigger("ctrl-p 1".to_string()));
}

#[test]
fn test_short_persisted_trigger_to_user_defined_keybinding() -> Result<()> {
    let persisted_trigger = PersistedTrigger("ctrl-x".to_string());
    let keybinding = UserDefinedKeybinding::try_from(persisted_trigger)?;

    let correct_keybinding =
        UserDefinedKeybinding::Keystrokes(vec1![Keystroke::parse("ctrl-x").unwrap()]);

    assert_eq!(keybinding, correct_keybinding);
    Ok(())
}

#[test]
fn test_long_persisted_trigger_to_user_defined_keybinding() -> Result<()> {
    let persisted_trigger = PersistedTrigger("ctrl-x 8".to_string());
    let keybinding = UserDefinedKeybinding::try_from(persisted_trigger)?;

    let correct_keybinding = UserDefinedKeybinding::Keystrokes(vec1![
        Keystroke::parse("ctrl-x").unwrap(),
        Keystroke::parse("8").unwrap()
    ]);

    assert_eq!(keybinding, correct_keybinding);
    Ok(())
}

#[test]
fn test_persisted_trigger_to_removed_user_keybinding() -> Result<()> {
    let persisted_trigger = PersistedTrigger(REMOVED_KEYBINDING_SERIALIZATION.to_string());
    let keybinding = UserDefinedKeybinding::try_from(persisted_trigger)?;

    assert_eq!(keybinding, UserDefinedKeybinding::Removed);
    Ok(())
}

#[test]
fn test_removed_user_keybinding_to_persisted_trigger() {
    let keybinding = UserDefinedKeybinding::Removed;
    let persisted_trigger: PersistedTrigger = keybinding.into();

    assert_eq!(
        persisted_trigger,
        PersistedTrigger(REMOVED_KEYBINDING_SERIALIZATION.to_string())
    );
}

#[test]
fn test_unparsable_persisted_trigger() {
    let persisted_trigger = PersistedTrigger("".to_string());
    let keybinding = UserDefinedKeybinding::try_from(persisted_trigger);

    assert!(keybinding.is_err());
}

#[test]
fn test_invalid_keybindings_file_is_not_overwritten() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("keybindings.yaml");
    let original = "\"editor:delete_all_left\": cmd-shift-A\nnot valid yaml: [unclosed\n";
    fs::write(&path, original).unwrap();

    let result = update_custom_keybindings_file(&path, |map| {
        map.0.insert(
            "workspace:show_settings".to_string(),
            PersistedTrigger("ctrl-,".to_string()),
        );
    });

    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(!backup_path(&path).exists());
}

#[test]
fn test_valid_keybindings_file_preserves_existing_entries() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("keybindings.yaml");
    let original = "\"editor:delete_all_left\": cmd-shift-A\n";
    fs::write(&path, original).unwrap();

    update_custom_keybindings_file(&path, |map| {
        map.0.insert(
            "workspace:show_settings".to_string(),
            PersistedTrigger("ctrl-,".to_string()),
        );
    })
    .unwrap();

    let saved = read_custom_keybindings_from(&path).unwrap();
    assert_eq!(saved.0.len(), 2);
    assert_eq!(
        saved.0.get("editor:delete_all_left"),
        Some(&PersistedTrigger("cmd-shift-A".to_string()))
    );
    assert_eq!(
        saved.0.get("workspace:show_settings"),
        Some(&PersistedTrigger("ctrl-,".to_string()))
    );
    assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), original);
}

#[test]
fn test_missing_keybindings_file_is_created() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("config").join("keybindings.yaml");

    update_custom_keybindings_file(&path, |map| {
        map.0.insert(
            "workspace:show_settings".to_string(),
            PersistedTrigger("ctrl-,".to_string()),
        );
    })
    .unwrap();

    let saved = read_custom_keybindings_from(&path).unwrap();
    assert_eq!(
        saved.0.get("workspace:show_settings"),
        Some(&PersistedTrigger("ctrl-,".to_string()))
    );
    assert!(!backup_path(&path).exists());
}

#[test]
fn test_keybindings_file_without_entries_is_read_as_empty() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("keybindings.yaml");
    fs::write(&path, "# my keybindings\n---\n").unwrap();

    let saved = read_custom_keybindings_from(&path).unwrap();

    assert!(saved.0.is_empty());
}
