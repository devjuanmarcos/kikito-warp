//! Unpacked extensions of the project browser, and the pages they show beside a web page.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use super::BrowserPage;

/// Folder beside the browser profile holding unpacked extensions, one subfolder each.
pub const EXTENSIONS_DIR: &str = "extensions";

/// Unpacked extensions in `dir`: its subfolders holding a `manifest.json`.
pub fn extension_folders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut folders = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|folder| folder.join("manifest.json").is_file())
        .collect::<Vec<_>>();
    folders.sort();
    folders
}

fn is_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte))
}

/// Resolves the URL of `panel` with the extension API's number for the page whose DevTools target
/// is `target`, which is how Chrome tells a side panel the tab it belongs to.
fn panel_url_script(panel: &str, target: &str) -> String {
    let panel = serde_json::Value::from(panel);
    let target = serde_json::Value::from(target);
    format!(
        "(async () => {{
            const url = new URL({panel}, location.origin);
            const targets = chrome.debugger ? await chrome.debugger.getTargets() : [];
            const tab = targets.find(entry => entry.id === {target})?.tabId;
            if (tab !== undefined) url.searchParams.set('tabId', tab);
            return url.href;
        }})()"
    )
}

impl BrowserPage {
    /// Shows the `panel` page of an installed extension, tied to the page with DevTools target
    /// `target`. Web content cannot navigate to extension pages, and neither can [`Self::navigate`].
    pub async fn open_extension_panel(&self, id: &str, panel: &str, target: &str) -> Result<()> {
        anyhow::ensure!(!self.is_closed(), "browser page is closed");
        anyhow::ensure!(is_extension_id(id), "invalid browser extension ID");
        // The extension API only exists on the extension's own origin, and the manifest is the one
        // document there that runs no code.
        self.navigate_devtools(&format!("chrome-extension://{id}/manifest.json"))
            .await?;
        let params = serde_json::json!({
            "expression": panel_url_script(panel, target),
            "awaitPromise": true,
            "returnByValue": true,
        });
        let response = self
            .devtools_command("Runtime.evaluate", &params.to_string())
            .await?;
        let response: serde_json::Value = serde_json::from_str(&response)?;
        let url = response["result"]["value"]
            .as_str()
            .filter(|url| url.starts_with(&format!("chrome-extension://{id}/")))
            .context("the extension did not resolve its panel")?;
        self.navigate_devtools(url).await
    }

    async fn navigate_devtools(&self, url: &str) -> Result<()> {
        let params = serde_json::json!({ "url": url }).to_string();
        let response = self.devtools_command("Page.navigate", &params).await?;
        let response: serde_json::Value = serde_json::from_str(&response)?;
        if let Some(error) = response["errorText"]
            .as_str()
            .filter(|text| !text.is_empty())
        {
            anyhow::bail!("extension page failed to load: {error}");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "browser_extensions_tests.rs"]
mod tests;
