//! Preferences of the project browser pane.

use enum_iterator::Sequence;
use serde::{Deserialize, Serialize};
use settings::macros::define_settings_group;
use settings::{SupportedPlatforms, SyncToCloud};

/// Search engine used when the address bar input is not an address.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Deserialize,
    Serialize,
    Sequence,
    schemars::JsonSchema,
    settings_value::SettingsValue,
)]
#[serde(rename_all = "snake_case")]
#[schemars(description = "Motor de busca da barra de endereço do navegador.")]
pub enum SearchEngine {
    #[default]
    #[serde(rename = "duckduckgo")]
    DuckDuckGo,
    Google,
    Bing,
    Brave,
    Startpage,
}

impl SearchEngine {
    /// Engine id understood by `project_browser::omnibox::address`.
    pub fn omnibox_id(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "ddg",
            Self::Google => "google",
            Self::Bing => "bing",
            Self::Brave => "brave",
            Self::Startpage => "startpage",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::Brave => "Brave Search",
            Self::Startpage => "Startpage",
        }
    }
}

define_settings_group!(BrowserSettings, settings: [
    search_engine: BrowserSearchEngine {
        type: SearchEngine,
        default: SearchEngine::DuckDuckGo,
        supported_platforms: SupportedPlatforms::ALL,
        sync_to_cloud: SyncToCloud::Never,
        surface: settings::SettingSurfaces::GUI,
        private: false,
        toml_path: "browser.search_engine",
        description: "The search engine the browser address bar uses for text that is not an address.",
    },
]);

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
