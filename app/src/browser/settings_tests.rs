use enum_iterator::all;

use super::*;

#[test]
fn search_engines_have_distinct_ids_and_labels() {
    let engines = all::<SearchEngine>().collect::<Vec<_>>();
    for (index, engine) in engines.iter().enumerate() {
        for other in &engines[index + 1..] {
            assert_ne!(engine.omnibox_id(), other.omnibox_id());
            assert_ne!(engine.label(), other.label());
        }
    }
}

#[test]
fn search_engine_round_trips_through_its_stored_name() {
    for (engine, stored) in [
        (SearchEngine::DuckDuckGo, "\"duckduckgo\""),
        (SearchEngine::Google, "\"google\""),
        (SearchEngine::Bing, "\"bing\""),
        (SearchEngine::Brave, "\"brave\""),
        (SearchEngine::Startpage, "\"startpage\""),
    ] {
        assert_eq!(serde_json::to_string(&engine).unwrap(), stored);
        assert_eq!(
            serde_json::from_str::<SearchEngine>(stored).unwrap(),
            engine
        );
    }
}

#[cfg(feature = "project-browser")]
#[test]
fn every_search_engine_matches_an_omnibox_engine() {
    use project_browser::omnibox::{SEARCH_ENGINES, address};

    for engine in all::<SearchEngine>() {
        let (id, label, template) = SEARCH_ENGINES
            .iter()
            .find(|entry| entry.0 == engine.omnibox_id())
            .copied()
            .unwrap_or_else(|| panic!("{engine:?} has no omnibox engine"));
        assert_eq!(label, engine.label());

        let expected_host = url::Url::parse(&template.replace("{q}", "x"))
            .unwrap()
            .host_str()
            .map(str::to_owned);
        let resolved = address("pão com café", id).unwrap();
        assert_eq!(resolved.host_str().map(str::to_owned), expected_host);
    }
}

#[cfg(feature = "project-browser")]
#[test]
fn default_search_engine_is_the_omnibox_fallback() {
    use project_browser::omnibox::SEARCH_ENGINES;

    assert_eq!(SearchEngine::default().omnibox_id(), SEARCH_ENGINES[0].0);
}
