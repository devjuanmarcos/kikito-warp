use enum_iterator::all;

use super::*;

#[test]
fn search_engine_index_matches_the_dropdown_order() {
    for (index, engine) in all::<SearchEngine>().enumerate() {
        assert_eq!(search_engine_index(engine), index);
    }
}

#[test]
fn default_search_engine_is_the_first_dropdown_item() {
    assert_eq!(search_engine_index(SearchEngine::default()), 0);
}
