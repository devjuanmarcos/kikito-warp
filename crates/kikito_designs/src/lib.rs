//! Claude artifacts (design systems, canvases, slides, docs) by Kikito project. The app's
//! "Designs" panel and the Kikito MCP server share these files:
//!
//! - `<project>/.kikito/designs.json`: the artifacts linked to a project.
//! - `~/.kikito/artifacts-catalog.json`: the last listing of the account's artifacts, handed over
//!   by a Claude agent because claude.ai has no public API for it.
//!
//! Only links and labels are stored, never artifact content or credentials.

mod storage;

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};
pub use storage::{
    catalog_path, load_catalog, load_project, project_file, save_catalog, save_project,
    update_project,
};
use url::Url;

const MAX_TITLE_CHARS: usize = 200;
/// Words shorter than this say nothing about which project a title belongs to.
const MIN_MATCH_CHARS: usize = 3;
const ARTIFACT_PATHS: [&str; 4] = ["artifact", "artifacts", "code", "public"];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesignKind {
    DesignSystem,
    Design,
    Slides,
    Document,
    #[default]
    #[serde(other)]
    Page,
}

impl DesignKind {
    /// Reads the type title claude.ai gives an artifact, e.g. "Design System" or "Slides".
    pub fn from_type_title(title: &str) -> Self {
        let title = title.trim().to_lowercase().replace(['_', '-'], " ");
        match title.as_str() {
            "design system" => Self::DesignSystem,
            "design" | "migrated design" => Self::Design,
            "slides" | "slide deck" => Self::Slides,
            "docs" | "doc" | "document" => Self::Document,
            _ => Self::Page,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::DesignSystem => "Design system",
            Self::Design => "Telas",
            Self::Slides => "Slides",
            Self::Document => "Documento",
            Self::Page => "Página",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Design {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub kind: DesignKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The project's reference design system; at most one per project.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main: bool,
    /// The user chose `title`, so the account's listing does not replace it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub renamed: bool,
}

impl Design {
    /// `None` when `url` is not a claude.ai artifact link.
    pub fn new(
        url: &str,
        title: &str,
        kind: DesignKind,
        updated_at: Option<String>,
    ) -> Option<Self> {
        let url = normalize_url(url)?;
        let title = clean_title(title);
        Some(Self {
            title: if title.is_empty() {
                "Artefato sem nome".to_owned()
            } else {
                title
            },
            url,
            kind,
            updated_at: updated_at.filter(|date| parse_date(date, &Local).is_some()),
            main: false,
            renamed: false,
        })
    }

    /// Whether nobody has told the artifact's real name yet.
    pub fn has_placeholder_title(&self) -> bool {
        !self.renamed && self.title == placeholder_title(&self.url)
    }

    /// Day of the last update in the local time zone.
    pub fn updated_date(&self) -> Option<NaiveDate> {
        self.updated_at
            .as_deref()
            .and_then(|date| parse_date(date, &Local))
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProjectDesigns {
    #[serde(default)]
    pub designs: Vec<Design>,
}

impl ProjectDesigns {
    pub fn contains(&self, url: &str) -> bool {
        self.designs.iter().any(|design| design.url == url)
    }

    pub fn main(&self) -> Option<&Design> {
        self.designs.iter().find(|design| design.main)
    }

    /// Adds `design`, or refreshes its labels when already linked. The first design system linked
    /// becomes the main one.
    pub fn link(&mut self, mut design: Design) {
        match self.designs.iter_mut().find(|item| item.url == design.url) {
            Some(existing) => {
                design.main = existing.main;
                if existing.renamed {
                    design.title = std::mem::take(&mut existing.title);
                    design.renamed = true;
                }
                *existing = design;
            }
            None => {
                design.main = design.kind == DesignKind::DesignSystem && self.main().is_none();
                self.designs.push(design);
            }
        }
    }

    /// Returns whether `url` was linked.
    pub fn unlink(&mut self, url: &str) -> bool {
        let before = self.designs.len();
        self.designs.retain(|design| design.url != url);
        self.designs.len() != before
    }

    /// Names a linked artifact for this project only. An empty `title` gives up the chosen name.
    pub fn rename(&mut self, url: &str, title: &str) {
        let title = clean_title(title);
        if let Some(design) = self.designs.iter_mut().find(|design| design.url == url) {
            design.renamed = !title.is_empty();
            design.title = if title.is_empty() {
                placeholder_title(url)
            } else {
                title
            };
        }
    }

    /// Replaces a placeholder with the title the artifact's page shows.
    pub fn set_page_title(&mut self, url: &str, title: &str) {
        let title = clean_title(title);
        if let Some(design) = self
            .designs
            .iter_mut()
            .find(|design| design.url == url && design.has_placeholder_title())
            && !title.is_empty()
        {
            design.title = title;
        }
    }

    /// Returns whether `url` is a linked design system, now the main one.
    pub fn set_main(&mut self, url: &str) -> bool {
        let valid = self
            .designs
            .iter()
            .any(|design| design.url == url && design.kind == DesignKind::DesignSystem);
        if valid {
            for design in &mut self.designs {
                design.main = design.url == url;
            }
        }
        valid
    }

    /// Takes titles, types and dates from the newer account listing.
    pub fn refresh_from(&mut self, catalog: &Catalog) {
        for design in &mut self.designs {
            if let Some(listed) = catalog.find(&design.url) {
                let main = design.main && listed.kind == DesignKind::DesignSystem;
                let title = if design.renamed {
                    std::mem::take(&mut design.title)
                } else {
                    listed.title.clone()
                };
                *design = Design {
                    main,
                    title,
                    renamed: design.renamed,
                    ..listed.clone()
                };
            }
        }
    }

    /// Files under a project may come from someone else's repository: keeps only valid artifact
    /// links, single-line titles and one main design system.
    fn sanitized(self) -> Self {
        let mut clean = Self::default();
        let mut main = None;
        for design in self.designs {
            let wants_main = design.main && design.kind == DesignKind::DesignSystem;
            let renamed = design.renamed;
            let Some(mut design) =
                Design::new(&design.url, &design.title, design.kind, design.updated_at)
            else {
                continue;
            };
            design.renamed = renamed;
            if clean.contains(&design.url) {
                continue;
            }
            if wants_main && main.is_none() {
                main = Some(design.url.clone());
            }
            clean.designs.push(design);
        }
        if let Some(url) = main {
            clean.set_main(&url);
        }
        clean
    }
}

/// The account's artifacts as last listed by an agent.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub synced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub designs: Vec<Design>,
}

impl Catalog {
    pub fn find(&self, url: &str) -> Option<&Design> {
        self.designs.iter().find(|design| design.url == url)
    }

    /// Replaces the listing, or adds to it when `append` (listings sent in parts).
    pub fn sync(&mut self, designs: Vec<Design>, append: bool, now: DateTime<Utc>) {
        if !append {
            self.designs.clear();
        }
        for design in designs {
            match self.designs.iter_mut().find(|item| item.url == design.url) {
                Some(existing) => *existing = design,
                None => self.designs.push(design),
            }
        }
        self.synced_at = Some(now);
    }

    fn sanitized(self) -> Self {
        Self {
            synced_at: self.synced_at,
            designs: self
                .designs
                .into_iter()
                .filter_map(|design| {
                    Design::new(&design.url, &design.title, design.kind, design.updated_at)
                })
                .collect(),
        }
    }
}

/// Canonical `https://claude.ai/…` artifact link, without query or fragment; `None` for anything
/// else.
pub fn normalize_url(url: &str) -> Option<String> {
    let mut url = Url::parse(url.trim()).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("claude.ai")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let segments: Vec<String> = url
        .path_segments()?
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect();
    let first = segments.first()?;
    let is_artifact = segments.len() >= 2
        && ARTIFACT_PATHS.contains(&first.as_str())
        && segments[..segments.len() - 1]
            .iter()
            .any(|segment| segment == "artifact" || segment == "artifacts");
    if !is_artifact {
        return None;
    }
    url.set_path(&segments.join("/"));
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

/// Whether a title mentions the project, ignoring case, accents and separators: "nuvah" matches
/// "NUVAH + shadcn", "kikito-warp" matches "Kikito Terminal".
pub fn matches_project(title: &str, project: &str) -> bool {
    let title = fold(title);
    let project = fold(project);
    let joined: String = project.split_whitespace().collect();
    let compact_title: String = title.split_whitespace().collect();
    if joined.chars().count() >= MIN_MATCH_CHARS && compact_title.contains(&joined) {
        return true;
    }
    project
        .split_whitespace()
        .next()
        .filter(|word| word.chars().count() >= MIN_MATCH_CHARS)
        .is_some_and(|word| title.split_whitespace().any(|part| part == word))
}

/// Lowercase text without Portuguese accents, with separators as spaces, for matching.
pub fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|character| match character {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            character if character.is_alphanumeric() => character,
            _ => ' ',
        })
        .collect()
}

/// Title of an artifact known only by its link.
pub fn placeholder_title(url: &str) -> String {
    let id = url.rsplit('/').next().unwrap_or_default();
    let short: String = id.chars().take(8).collect();
    format!("Artefato {short}")
}

/// Artifact link and name of an open page, from its address and title. `None` while the page has
/// no title of its own.
pub fn artifact_page(url: &str, title: &str) -> Option<(String, String)> {
    let url = normalize_url(url)?;
    let title = clean_title(title);
    let name = [" | Claude", " - Claude", " \\ Claude"]
        .into_iter()
        .find_map(|suffix| title.strip_suffix(suffix))
        .unwrap_or(&title)
        .trim();
    let is_generic = name.is_empty()
        || ["claude", "claude.ai"].contains(&name.to_lowercase().as_str())
        || name.contains("://")
        || name.starts_with("claude.ai/");
    (!is_generic).then(|| (url, name.to_owned()))
}

fn clean_title(title: &str) -> String {
    let printable: String = title
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    printable
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE_CHARS)
        .collect()
}

fn parse_date(date: &str, zone: &impl TimeZone) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(date)
        .map(|date| date.with_timezone(zone).date_naive())
        .or_else(|_| NaiveDate::parse_from_str(date, "%Y-%m-%d"))
        .ok()
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
