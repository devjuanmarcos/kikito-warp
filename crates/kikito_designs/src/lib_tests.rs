use std::fs;

use chrono::FixedOffset;

use super::*;

const URL: &str = "https://claude.ai/artifact/abc";

fn design(url: &str, title: &str, kind: DesignKind) -> Design {
    Design::new(url, title, kind, None).unwrap()
}

#[test]
fn only_claude_artifact_links_are_accepted() {
    for (input, expected) in [
        (URL, URL),
        (" https://claude.ai/artifact/abc/?x=1#artboard-A ", URL),
        (
            "https://claude.ai/code/artifact/abc",
            "https://claude.ai/code/artifact/abc",
        ),
        (
            "https://claude.ai/public/artifacts/abc",
            "https://claude.ai/public/artifacts/abc",
        ),
    ] {
        assert_eq!(normalize_url(input).as_deref(), Some(expected), "{input}");
    }
    for input in [
        "http://claude.ai/artifact/abc",
        "https://claude.ai.evil.com/artifact/abc",
        "https://user@claude.ai/artifact/abc",
        "https://claude.ai:444/artifact/abc",
        "https://claude.ai/artifact/",
        "https://claude.ai/code/artifacts",
        "https://claude.ai/logout",
        "javascript:alert(1)",
        "abc",
    ] {
        assert_eq!(normalize_url(input), None, "{input}");
    }
}

#[test]
fn titles_become_one_line() {
    let design = design(URL, "Kikito\r\nrm -rf /\u{1b}[0m", DesignKind::Page);
    assert_eq!(design.title, "Kikito rm -rf / [0m");
}

#[test]
fn first_design_system_is_the_main_one_until_changed() {
    let mut project = ProjectDesigns::default();
    let other = "https://claude.ai/artifact/other";
    project.link(design(
        "https://claude.ai/artifact/t",
        "Telas",
        DesignKind::Design,
    ));
    assert!(project.main().is_none());
    project.link(design(URL, "DS", DesignKind::DesignSystem));
    project.link(design(other, "DS 2", DesignKind::DesignSystem));
    assert_eq!(project.main().unwrap().url, URL);
    assert!(project.set_main(other));
    assert!(!project.set_main("https://claude.ai/artifact/t"));
    assert_eq!(project.main().unwrap().url, other);
    project.link(design(other, "Novo nome", DesignKind::DesignSystem));
    assert_eq!(project.main().unwrap().title, "Novo nome");
    assert!(project.unlink(other));
    assert!(!project.unlink(other));
    assert_eq!(project.designs.len(), 2);
}

#[test]
fn project_names_match_titles() {
    assert!(matches_project("NUVAH + shadcn · Design System", "nuvah"));
    assert!(matches_project("Kikito Terminal", "KIKITO WARP"));
    assert!(matches_project("AgoraVai design system", "agora-vai"));
    assert!(matches_project("Gestão de obras", "gestao"));
    assert!(!matches_project("Kikitos", "kikito warp"));
    assert!(!matches_project("Modelo de case", "de"));
}

#[test]
fn catalog_syncs_whole_or_in_parts() {
    let mut catalog = Catalog::default();
    let now = Utc::now();
    let other = "https://claude.ai/artifact/other";
    catalog.sync(vec![design(URL, "A", DesignKind::Page)], false, now);
    catalog.sync(vec![design(other, "B", DesignKind::Page)], true, now);
    assert_eq!(catalog.designs.len(), 2);
    catalog.sync(vec![design(other, "C", DesignKind::Page)], false, now);
    assert_eq!(catalog.designs.len(), 1);
    assert_eq!(catalog.find(other).unwrap().title, "C");
}

#[test]
fn stored_links_round_trip_and_foreign_entries_are_dropped() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(
        load_project(folder.path()).unwrap(),
        ProjectDesigns::default()
    );
    update_project(folder.path(), |project| {
        project.link(design(URL, "Ação", DesignKind::DesignSystem))
    })
    .unwrap();
    let loaded = load_project(folder.path()).unwrap();
    assert_eq!(loaded.main().unwrap().title, "Ação");

    fs::write(
        project_file(folder.path()),
        r#"{"designs":[{"url":"https://evil.com/artifact/x","title":"x"},
            {"url":"https://claude.ai/artifact/ok","title":"ok","kind":"novo_tipo"}]}"#,
    )
    .unwrap();
    let loaded = load_project(folder.path()).unwrap();
    assert_eq!(loaded.designs.len(), 1);
    assert_eq!(loaded.designs[0].kind, DesignKind::Page);
}

#[test]
fn an_unreadable_file_is_never_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = project_file(folder.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{ quebrado").unwrap();
    assert!(update_project(folder.path(), |_| ()).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ quebrado");
}

#[test]
fn timestamps_use_the_local_day_and_plain_dates_stay_put() {
    let brasilia = FixedOffset::west_opt(3 * 3600).unwrap();
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day);
    assert_eq!(parse_date("2026-12-23T00:22:10Z", &brasilia), day(22));
    assert_eq!(parse_date("2026-12-23T12:00:00Z", &brasilia), day(23));
    assert_eq!(parse_date("2026-12-23", &brasilia), day(23));
    assert_eq!(parse_date("ontem", &brasilia), None);
}

#[test]
fn a_chosen_name_survives_listings_and_new_links() {
    let folder = tempfile::tempdir().unwrap();
    update_project(folder.path(), |project| {
        project.link(design(URL, "Artefato abc", DesignKind::Page));
        project.rename(URL, "  Loja\nnova ");
    })
    .unwrap();
    let mut project = load_project(folder.path()).unwrap();
    assert_eq!(project.designs[0].title, "Loja nova");

    let mut catalog = Catalog::default();
    let listed = design(URL, "Nome da conta", DesignKind::DesignSystem);
    catalog.sync(vec![listed.clone()], false, Utc::now());
    project.refresh_from(&catalog);
    project.link(listed);
    assert_eq!(project.designs[0].title, "Loja nova");
    assert_eq!(project.designs[0].kind, DesignKind::DesignSystem);

    project.rename(URL, " ");
    project.refresh_from(&catalog);
    assert_eq!(project.designs[0].title, "Nome da conta");
}

#[test]
fn an_open_page_names_only_an_artifact_without_a_name() {
    let mut project = ProjectDesigns::default();
    project.link(design(URL, &placeholder_title(URL), DesignKind::Page));
    let (url, title) = artifact_page(
        &format!("{URL}?x=1"),
        "NUVAH + shadcn · Design System | Claude",
    )
    .unwrap();
    project.set_page_title(&url, &title);
    assert_eq!(project.designs[0].title, "NUVAH + shadcn · Design System");
    project.set_page_title(&url, "Outro");
    assert_eq!(project.designs[0].title, "NUVAH + shadcn · Design System");

    for title in ["", "Claude", "claude.ai", "claude.ai/artifact/abc"] {
        assert_eq!(artifact_page(URL, title), None, "{title}");
    }
    assert_eq!(artifact_page("https://claude.ai/login", "Entrar"), None);
}
