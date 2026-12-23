use chrono::{Duration, TimeZone as _};

use super::*;

fn design(id: &str, title: &str, kind: DesignKind, date: &str) -> Design {
    let url = format!("https://claude.ai/artifact/{id}");
    Design::new(&url, title, kind, Some(date.to_owned())).unwrap()
}

fn project(id: ProjectId, name: &str, designs: Vec<Design>) -> ProjectLinks {
    let mut links = ProjectDesigns::default();
    for design in designs {
        links.link(design);
    }
    ProjectLinks {
        id,
        name: name.to_owned(),
        links,
    }
}

fn catalog(designs: Vec<Design>) -> Catalog {
    Catalog {
        synced_at: None,
        designs,
    }
}

fn titles(groups: &[Group]) -> Vec<(&str, Vec<&str>)> {
    groups
        .iter()
        .map(|group| {
            let designs = group.designs.iter().map(|design| design.title.as_str());
            (group.title.as_str(), designs.collect())
        })
        .collect()
}

#[test]
fn groups_put_the_selected_project_first_and_unlinked_last() {
    let kikito = design("k", "Kikito", DesignKind::DesignSystem, "2026-10-20");
    let nuvah = design("n", "NUVAH", DesignKind::Slides, "2026-12-19");
    let loose = design("x", "Solto", DesignKind::Page, "2026-12-01");
    let projects = [
        project(1, "nuvah", vec![nuvah.clone()]),
        project(2, "kikito", vec![kikito.clone()]),
    ];
    let catalog = catalog(vec![kikito, nuvah, loose]);
    let groups = all_groups(&projects, Some(2), &catalog, KindFilter::All);
    assert_eq!(
        titles(&groups),
        [
            ("kikito · este projeto", vec!["Kikito"]),
            ("nuvah", vec!["NUVAH"]),
            ("Sem projeto", vec!["Solto"]),
        ]
    );
    let groups = all_groups(&projects, Some(2), &catalog, KindFilter::Documents);
    assert_eq!(titles(&groups), [("Sem projeto", vec!["Solto"])]);
    assert_eq!(total(&projects, &catalog), 3);
}

#[test]
fn main_design_system_leads_then_newest() {
    let links = project(
        1,
        "p",
        vec![
            design("a", "Principal", DesignKind::DesignSystem, "2026-01-01"),
            design("b", "Antigo", DesignKind::DesignSystem, "2026-02-01"),
            design("c", "Novo", DesignKind::DesignSystem, "2026-03-01"),
        ],
    )
    .links;
    assert_eq!(
        titles(&project_groups(&links, KindFilter::All)),
        [("Design systems", vec!["Principal", "Novo", "Antigo"])]
    );
}

#[test]
fn candidates_suggest_by_name_search_and_accept_a_pasted_link() {
    let taken = design("t", "Kikito de outro", DesignKind::Design, "2026-01-01");
    let projects = [
        project(1, "kikito-warp", vec![]),
        project(2, "outro", vec![taken.clone()]),
    ];
    let catalog = catalog(vec![
        design(
            "k",
            "Kikito Terminal",
            DesignKind::DesignSystem,
            "2026-10-20",
        ),
        design("a", "Ação de vendas", DesignKind::Page, "2026-12-01"),
        taken,
    ]);
    assert_eq!(
        titles(&candidates(&projects, &projects[0], &catalog, "")),
        [
            ("Sugeridos pelo nome", vec!["Kikito Terminal"]),
            ("Outros da conta", vec!["Ação de vendas", "Kikito de outro"]),
        ]
    );
    assert_eq!(
        titles(&candidates(&projects, &projects[0], &catalog, "acao")),
        [("Outros da conta", vec!["Ação de vendas"])]
    );
    let link = "https://claude.ai/artifact/1234567890?x=1";
    assert_eq!(
        titles(&candidates(&projects, &projects[0], &catalog, link)),
        [("Link colado", vec!["Artefato 12345678"])]
    );
}

#[test]
fn dates_and_listing_age_read_naturally() {
    let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    let recent = design("a", "A", DesignKind::Design, "2026-10-20T10:00:00Z");
    assert_eq!(subtitle(&recent, today), "Telas · 20 de out");
    let old = design("a", "A", DesignKind::Slides, "2025-03-01");
    assert_eq!(subtitle(&old, today), "Slides · 1 de mar de 2025");

    let now = Utc.with_ymd_and_hms(2026, 12, 22, 12, 0, 0).unwrap();
    for (age, expected) in [
        (Duration::seconds(5), ("Atualizado agora", false)),
        (Duration::minutes(5), ("Atualizado há 5 min", false)),
        (Duration::hours(2), ("Atualizado há 2 h", false)),
        (Duration::days(1), ("Atualizado há 1 dia", false)),
        (Duration::days(12), ("Atualizado há 12 dias", true)),
    ] {
        let (label, stale) = sync_label(Some(now - age), now);
        assert_eq!((label.as_str(), stale), expected);
    }
    assert_eq!(sync_label(None, now).0, "Sem lista ainda");
}
