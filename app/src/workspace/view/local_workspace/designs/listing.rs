//! What the Designs panel lists and how it words it.

use chrono::{DateTime, Datelike as _, NaiveDate, Utc};
use kikito_designs::{Catalog, Design, DesignKind, ProjectDesigns, fold, matches_project};

use crate::local_workspace::model::ProjectId;

/// Listings older than this are flagged as possibly missing new artifacts.
const STALE_AFTER_DAYS: i64 = 7;
const MONTHS: [&str; 12] = [
    "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KindFilter {
    All,
    DesignSystems,
    Designs,
    Slides,
    Documents,
}

impl KindFilter {
    pub(super) const ALL: [KindFilter; 5] = [
        KindFilter::All,
        KindFilter::DesignSystems,
        KindFilter::Designs,
        KindFilter::Slides,
        KindFilter::Documents,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "Tudo",
            Self::DesignSystems => "Design systems",
            Self::Designs => "Telas",
            Self::Slides => "Slides",
            Self::Documents => "Docs",
        }
    }

    fn accepts(self, kind: DesignKind) -> bool {
        match self {
            Self::All => true,
            Self::DesignSystems => kind == DesignKind::DesignSystem,
            Self::Designs => kind == DesignKind::Design,
            Self::Slides => kind == DesignKind::Slides,
            Self::Documents => matches!(kind, DesignKind::Document | DesignKind::Page),
        }
    }
}

/// Links of one Kikito project.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ProjectLinks {
    pub id: ProjectId,
    pub name: String,
    pub links: ProjectDesigns,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Group {
    pub title: String,
    pub designs: Vec<Design>,
}

fn group(title: impl Into<String>, designs: Vec<Design>) -> Option<Group> {
    (!designs.is_empty()).then(|| Group {
        title: title.into(),
        designs,
    })
}

fn newest_first(mut designs: Vec<Design>) -> Vec<Design> {
    designs.sort_by_key(|design| (!design.main, std::cmp::Reverse(design.updated_date())));
    designs
}

pub(super) fn project_groups(links: &ProjectDesigns, filter: KindFilter) -> Vec<Group> {
    let (systems, others) = links
        .designs
        .iter()
        .filter(|design| filter.accepts(design.kind))
        .cloned()
        .partition(|design| design.kind == DesignKind::DesignSystem);
    [
        group("Design systems", newest_first(systems)),
        group("Telas e outros", newest_first(others)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Every known artifact by project, the selected project first and the unlinked ones last.
pub(super) fn all_groups(
    projects: &[ProjectLinks],
    selected: Option<ProjectId>,
    catalog: &Catalog,
    filter: KindFilter,
) -> Vec<Group> {
    let mut ordered: Vec<&ProjectLinks> = projects.iter().collect();
    ordered.sort_by_key(|project| Some(project.id) != selected);
    let mut groups: Vec<Group> = ordered
        .into_iter()
        .filter_map(|project| {
            let designs = project
                .links
                .designs
                .iter()
                .filter(|design| filter.accepts(design.kind))
                .cloned()
                .collect();
            let title = if Some(project.id) == selected {
                format!("{} · este projeto", project.name)
            } else {
                project.name.clone()
            };
            group(title, newest_first(designs))
        })
        .collect();
    let unlinked = catalog
        .designs
        .iter()
        .filter(|design| filter.accepts(design.kind) && !is_linked(projects, &design.url))
        .cloned()
        .collect();
    groups.extend(group("Sem projeto", newest_first(unlinked)));
    groups
}

fn is_linked(projects: &[ProjectLinks], url: &str) -> bool {
    projects.iter().any(|project| project.links.contains(url))
}

pub(super) fn total(projects: &[ProjectLinks], catalog: &Catalog) -> usize {
    let mut urls: Vec<&str> = projects
        .iter()
        .flat_map(|project| &project.links.designs)
        .chain(&catalog.designs)
        .map(|design| design.url.as_str())
        .collect();
    urls.sort_unstable();
    urls.dedup();
    urls.len()
}

/// Unlinked artifacts whose title mentions the project.
pub(super) fn suggestions(
    projects: &[ProjectLinks],
    project_name: &str,
    catalog: &Catalog,
) -> Vec<Design> {
    newest_first(
        catalog
            .designs
            .iter()
            .filter(|design| {
                !is_linked(projects, &design.url) && matches_project(&design.title, project_name)
            })
            .cloned()
            .collect(),
    )
}

/// Artifacts that can be linked to `project`, narrowed by `search`: suggestions by name, then the
/// rest. A pasted artifact link is offered even when no listing has it.
pub(super) fn candidates(
    projects: &[ProjectLinks],
    project: &ProjectLinks,
    catalog: &Catalog,
    search: &str,
) -> Vec<Group> {
    if let Some(url) = kikito_designs::normalize_url(search) {
        let pasted = catalog
            .find(&url)
            .cloned()
            .or_else(|| Design::new(&url, &pasted_title(&url), DesignKind::Page, None));
        return group("Link colado", pasted.into_iter().collect())
            .into_iter()
            .collect();
    }
    let needle = fold(search);
    let needle = needle.trim();
    let suggested = suggestions(projects, &project.name, catalog);
    let matches = |design: &Design| needle.is_empty() || fold(&design.title).contains(needle);
    let rest = catalog
        .designs
        .iter()
        .filter(|design| !project.links.contains(&design.url) && !suggested.contains(design))
        .filter(|design| matches(design))
        .cloned()
        .collect();
    let suggested = suggested.into_iter().filter(matches).collect();
    [
        group("Sugeridos pelo nome", suggested),
        group("Outros da conta", newest_first(rest)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn pasted_title(url: &str) -> String {
    let id = url.rsplit('/').next().unwrap_or_default();
    let short: String = id.chars().take(8).collect();
    format!("Artefato {short}")
}

pub(super) fn subtitle(design: &Design, today: NaiveDate) -> String {
    let kind = design.kind.label();
    match design.updated_date() {
        Some(date) => format!("{kind} · {}", date_label(date, today)),
        None => kind.to_owned(),
    }
}

fn date_label(date: NaiveDate, today: NaiveDate) -> String {
    let month = MONTHS[date.month0() as usize];
    if date.year() == today.year() {
        format!("{} de {month}", date.day())
    } else {
        format!("{} de {month} de {}", date.day(), date.year())
    }
}

/// Age of the account listing and whether it is old enough to miss new artifacts.
pub(super) fn sync_label(synced_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> (String, bool) {
    let Some(synced_at) = synced_at else {
        return ("Sem lista ainda".to_owned(), false);
    };
    let age = now.signed_duration_since(synced_at);
    let label = if age.num_minutes() < 1 {
        "Atualizado agora".to_owned()
    } else if age.num_hours() < 1 {
        format!("Atualizado há {} min", age.num_minutes())
    } else if age.num_days() < 1 {
        format!("Atualizado há {} h", age.num_hours())
    } else if age.num_days() == 1 {
        "Atualizado há 1 dia".to_owned()
    } else {
        format!("Atualizado há {} dias", age.num_days())
    };
    (label, age.num_days() >= STALE_AFTER_DAYS)
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
