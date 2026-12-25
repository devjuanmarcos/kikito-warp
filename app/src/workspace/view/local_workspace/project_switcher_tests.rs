use super::{fold, initial_selection, project_matches};
use crate::local_workspace::model::{ProjectId, WorkspaceModel};

struct Fixture {
    model: WorkspaceModel,
    api: ProjectId,
    web: ProjectId,
    site: ProjectId,
    notes: ProjectId,
}

fn fixture() -> Fixture {
    let mut model = WorkspaceModel::new();
    let acmeco = model.add_organization("Acmeco").unwrap();
    let pessoal = model.add_organization("Pessoal").unwrap();
    let api = model
        .add_project(acmeco, "acmeco-api", r"C:\acmeco\api")
        .unwrap();
    let web = model
        .add_project(acmeco, "acmeco-web", r"C:\acmeco\web")
        .unwrap();
    let site = model
        .add_project(pessoal, "Site da Associação", r"C:\pessoal\site")
        .unwrap();
    let notes = model
        .add_project(pessoal, "anotações", r"C:\pessoal\notes")
        .unwrap();
    Fixture {
        model,
        api,
        web,
        site,
        notes,
    }
}

fn ids(model: &WorkspaceModel, query: &str) -> Vec<ProjectId> {
    project_matches(model, query)
        .into_iter()
        .map(|found| found.project_id)
        .collect()
}

#[test]
fn fold_ignores_case_and_accents() {
    assert_eq!(fold("Associação"), "associacao");
    assert_eq!(fold("ÁÉÍÓÚ àâêô ãõ ü"), "aeiou aaeo ao u");
    assert_eq!(fold("Cafe\u{301}"), "cafe");
}

#[test]
fn empty_query_lists_every_project() {
    let fixture = fixture();
    let mut found = ids(&fixture.model, "  ");
    found.sort();
    let mut expected = vec![fixture.api, fixture.web, fixture.site, fixture.notes];
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn name_prefix_ranks_before_substring_and_organization_matches() {
    let fixture = fixture();
    // "web" is a substring of acmeco-web only; "acmeco" prefixes both Acmeco projects.
    assert_eq!(ids(&fixture.model, "web"), vec![fixture.web]);
    let acmeco = ids(&fixture.model, "ACMECO");
    assert_eq!(acmeco.len(), 2);
    assert!(acmeco.contains(&fixture.api) && acmeco.contains(&fixture.web));
    // "pessoal" only matches the organization name, which still finds its projects.
    let pessoal = ids(&fixture.model, "pessoal");
    assert_eq!(pessoal.len(), 2);
    assert!(pessoal.contains(&fixture.site) && pessoal.contains(&fixture.notes));
    // A name prefix beats a project that only matches through its organization.
    assert_eq!(ids(&fixture.model, "an")[0], fixture.notes);
}

#[test]
fn matching_is_accent_insensitive_in_both_directions() {
    let fixture = fixture();
    assert_eq!(ids(&fixture.model, "associacao"), vec![fixture.site]);
    assert_eq!(ids(&fixture.model, "anotacoes"), vec![fixture.notes]);
    assert_eq!(ids(&fixture.model, "Anotaçõ"), vec![fixture.notes]);
}

#[test]
fn every_word_may_match_the_name_or_the_organization() {
    let fixture = fixture();
    assert_eq!(ids(&fixture.model, "pessoal site"), vec![fixture.site]);
    assert_eq!(ids(&fixture.model, "api acmeco"), vec![fixture.api]);
}

#[test]
fn fuzzy_matches_skipped_letters_and_rejects_unrelated_queries() {
    let fixture = fixture();
    assert_eq!(ids(&fixture.model, "mapi")[0], fixture.api);
    assert!(ids(&fixture.model, "zzz").is_empty());
}

#[test]
fn ties_go_to_the_most_recently_opened_project() {
    let mut fixture = fixture();
    fixture.model.select_project(fixture.web).unwrap();
    let found = project_matches(&fixture.model, "acmeco");
    assert_eq!(found[0].project_id, fixture.web);
    assert!(found[0].current);
    assert!(!found[1].current);
}

#[test]
fn initial_selection_skips_the_current_project_only_for_an_empty_query() {
    let mut fixture = fixture();
    fixture.model.select_project(fixture.api).unwrap();
    let all = project_matches(&fixture.model, "");
    assert_eq!(all[0].project_id, fixture.api);
    assert_eq!(initial_selection(&all, ""), 1);

    let filtered = project_matches(&fixture.model, "acmeco");
    assert_eq!(initial_selection(&filtered, "acmeco"), 0);

    let only_current = project_matches(&fixture.model, "acmeco-api");
    assert_eq!(initial_selection(&only_current, ""), 0);
    assert_eq!(initial_selection(&[], ""), 0);
}
