//! Installed browser extensions that offer a panel, read from their manifests.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use warpui::windowing::winit::browser::{EXTENSIONS_DIR, extension_folders};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BrowserExtension {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) icon: Option<PathBuf>,
    /// Page of the extension opened by its toolbar button.
    pub(super) panel: String,
}

impl BrowserExtension {
    /// Claude in Chrome only runs in the side panel of Chrome, Edge or Brave, which WebView2 lacks,
    /// and refuses to work in a page.
    pub(super) fn needs_native_side_panel(&self) -> bool {
        self.id == "fcoeoabgfenejglbffodgkkbkcdhcgfn"
    }
}

/// Extensions in the browser data folder with something to open from the toolbar.
pub(super) fn installed(data_dir: &Path) -> Vec<BrowserExtension> {
    extension_folders(&data_dir.join(EXTENSIONS_DIR))
        .iter()
        .filter_map(|folder| read(folder))
        .collect()
}

fn read(folder: &Path) -> Option<BrowserExtension> {
    let manifest = std::fs::read(folder.join("manifest.json")).ok()?;
    let manifest: Value = match serde_json::from_slice(&manifest) {
        Ok(manifest) => manifest,
        Err(error) => {
            log::warn!("Skipping browser extension with an invalid manifest: {error}");
            return None;
        }
    };
    let panel = manifest["side_panel"]["default_path"]
        .as_str()
        .or_else(|| manifest["action"]["default_popup"].as_str())
        .filter(|panel| !panel.is_empty())
        .map(str::to_owned)
        .or_else(|| undeclared_side_panel(folder, &manifest))?;
    let name = manifest["name"]
        .as_str()
        .filter(|name| !name.starts_with("__MSG_"))
        .map(str::to_owned)
        .or_else(|| Some(folder.file_name()?.to_string_lossy().into_owned()))?;
    Some(BrowserExtension {
        id: extension_id(folder, &manifest),
        name,
        icon: icon(folder, &manifest),
        panel,
    })
}

/// Claude in Chrome sets its panel per tab at run time, so the manifest only shows the permission.
fn undeclared_side_panel(folder: &Path, manifest: &Value) -> Option<String> {
    const PAGE: &str = "sidepanel.html";
    let permitted = manifest["permissions"]
        .as_array()?
        .iter()
        .any(|permission| permission == "sidePanel");
    (permitted && folder.join(PAGE).is_file()).then(|| PAGE.to_owned())
}

fn icon(folder: &Path, manifest: &Value) -> Option<PathBuf> {
    let (_, path) = manifest["icons"]
        .as_object()?
        .iter()
        .filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
        .max_by_key(|(size, _)| *size)?;
    let path = folder.join(path.trim_start_matches('/'));
    path.is_file().then_some(path)
}

/// Chromium's ID: the hash of the manifest's public key, or of the folder path without one,
/// written with the letters `a` to `p`.
fn extension_id(folder: &Path, manifest: &Value) -> String {
    let source = manifest["key"]
        .as_str()
        .and_then(|key| BASE64.decode(key).ok())
        .unwrap_or_else(|| {
            folder
                .to_string_lossy()
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect()
        });
    Sha256::digest(source)
        .iter()
        .take(16)
        .flat_map(|byte| [byte >> 4, byte & 0xf])
        .map(|nibble| char::from(b'a' + nibble))
        .collect()
}

#[cfg(test)]
#[path = "extensions_tests.rs"]
mod tests;
