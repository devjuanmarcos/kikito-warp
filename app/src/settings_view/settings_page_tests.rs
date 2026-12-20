use warpui::elements::Empty;
use warpui::{App, AppContext, Element, Entity, View};

use super::*;

struct TestView;

impl Entity for TestView {
    type Event = ();
}

impl View for TestView {
    fn ui_name() -> &'static str {
        "SettingsPageTestView"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }
}

struct StubWidget {
    terms: &'static str,
}

impl SettingsWidget for StubWidget {
    type View = TestView;

    fn search_terms(&self) -> &str {
        self.terms
    }

    fn render(&self, _: &Self::View, _: &Appearance, _: &AppContext) -> Box<dyn Element> {
        Empty::new().finish()
    }
}

fn widgets(terms: &[&'static str]) -> Vec<Box<dyn SettingsWidget<View = TestView>>> {
    terms
        .iter()
        .map(|&terms| Box::new(StubWidget { terms }) as Box<dyn SettingsWidget<View = TestView>>)
        .collect()
}

/// Startup and Tabs feed the Features section, Theme feeds Appearance and Misc is untagged.
fn sectioned_page() -> PageType<TestView> {
    PageType::new_categorized(
        vec![
            Category::new("Startup", widgets(&["restore session", "quit warning"]))
                .in_section(SettingsSection::Features),
            Category::new("Theme", widgets(&["theme session"]))
                .in_section(SettingsSection::Appearance),
            Category::new("Tabs", widgets(&["tab session placement"]))
                .in_section(SettingsSection::Features),
            Category::new("Misc", widgets(&["misc session"])),
        ],
        None,
    )
}

#[test]
fn match_data_for_counts_only_matches_in_categories_of_that_section() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = sectioned_page();
            let page_matches = page.update_filter("session", ctx);
            assert!(matches!(page_matches, MatchData::Countable(4)));

            assert!(matches!(
                page.match_data_for(SettingsSection::Features),
                MatchData::Countable(2)
            ));
            assert!(matches!(
                page.match_data_for(SettingsSection::Appearance),
                MatchData::Countable(1)
            ));
            assert!(matches!(
                page.match_data_for(SettingsSection::Privacy),
                MatchData::Countable(0)
            ));
        });
    });
}

#[test]
fn match_data_for_with_an_empty_query_reports_whether_the_section_has_content() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = sectioned_page();
            page.update_filter("", ctx);

            assert!(matches!(
                page.match_data_for(SettingsSection::Features),
                MatchData::Uncounted(true)
            ));
            assert!(matches!(
                page.match_data_for(SettingsSection::Privacy),
                MatchData::Uncounted(false)
            ));
        });
    });
}

#[test]
fn match_data_for_follows_the_latest_query() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = sectioned_page();
            page.update_filter("placement", ctx);
            assert!(matches!(
                page.match_data_for(SettingsSection::Features),
                MatchData::Countable(1)
            ));

            page.update_filter("", ctx);
            assert!(matches!(
                page.match_data_for(SettingsSection::Features),
                MatchData::Uncounted(true)
            ));
        });
    });
}

#[test]
fn untagged_categories_do_not_count_toward_any_section() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = sectioned_page();
            assert!(page.update_filter("misc", ctx).is_truthy());
            assert!(!page.match_data_for(SettingsSection::Features).is_truthy());
            assert!(!page.match_data_for(SettingsSection::Appearance).is_truthy());
        });
    });
}

#[test]
fn pages_without_categories_contribute_nothing_to_a_section() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = PageType::new_uncategorized(widgets(&["restore session"]), None);
            assert!(page.update_filter("session", ctx).is_truthy());
            assert!(!page.match_data_for(SettingsSection::Features).is_truthy());
        });
    });
}

#[test]
fn filtered_categories_keep_their_section() {
    App::test((), |mut app| async move {
        app.update(|ctx| {
            let mut page = sectioned_page();
            page.update_filter("session", ctx);

            let FilteredPageType::Categorized { categories, .. } = page.get_filtered() else {
                panic!("expected Categorized page");
            };
            let sections = categories
                .iter()
                .map(|category| (category.title, category.section))
                .collect::<Vec<_>>();
            assert_eq!(
                sections,
                vec![
                    ("Startup", Some(SettingsSection::Features)),
                    ("Theme", Some(SettingsSection::Appearance)),
                    ("Tabs", Some(SettingsSection::Features)),
                    ("Misc", None),
                ]
            );
        });
    });
}

#[test]
fn page_title_description_is_optional() {
    let title = PageTitle::<TestView>::new("Geral");
    assert_eq!(title.description, None);

    let title = title.with_description("Como o Kikito Terminal abre, fecha e cria abas.");
    assert_eq!(
        title.description,
        Some("Como o Kikito Terminal abre, fecha e cria abas.")
    );
}
