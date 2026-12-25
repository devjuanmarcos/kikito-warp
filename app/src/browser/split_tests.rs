use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::vec2f;

use super::*;

fn area() -> RectF {
    RectF::new(vec2f(100., 200.), vec2f(806., 500.))
}

#[test]
fn dropping_a_tab_pairs_it_on_the_chosen_side() {
    let mut pairs = SplitPairs::default();
    assert!(pairs.split(1, 2, Side::Right));
    let pair = pairs.pair_of(1).copied().unwrap();
    assert_eq!((pair.left, pair.right, pair.ratio), (1, 2, 0.5));
    assert_eq!(pairs.pair_of(2), Some(&pair));

    assert!(pairs.split(3, 4, Side::Left));
    let pair = pairs.pair_of(3).unwrap();
    assert_eq!((pair.left, pair.right), (4, 3));
}

#[test]
fn a_tab_cannot_split_with_itself() {
    let mut pairs = SplitPairs::default();
    assert!(!pairs.split(1, 1, Side::Right));
    assert_eq!(pairs.pair_of(1), None);
}

#[test]
fn joining_a_new_tab_replaces_the_previous_pair() {
    let mut pairs = SplitPairs::default();
    pairs.split(1, 2, Side::Right);
    pairs.split(1, 3, Side::Right);
    assert_eq!(pairs.pair_of(2), None);
    assert_eq!(pairs.pair_of(1).unwrap().partner(1), Some(3));
}

#[test]
fn dropping_a_partner_on_the_other_side_swaps_and_keeps_the_divider() {
    let mut pairs = SplitPairs::default();
    pairs.split(1, 2, Side::Right);
    pairs.set_ratio(1, 0.3);
    pairs.split(1, 2, Side::Left);
    let pair = pairs.pair_of(1).unwrap();
    assert_eq!((pair.left, pair.right), (2, 1));
    assert!((pair.ratio - 0.3).abs() < 1e-6);
}

#[test]
fn dropping_the_anchor_moves_it_inside_its_pair() {
    let mut pairs = SplitPairs::default();
    pairs.split(1, 2, Side::Right);
    pairs.set_ratio(1, 0.3);
    assert!(pairs.split(1, 1, Side::Right));
    let pair = pairs.pair_of(1).unwrap();
    assert_eq!((pair.left, pair.right), (2, 1));
    assert!((pair.ratio - 0.7).abs() < 1e-6);
}

#[test]
fn unsplit_and_missing_tabs_dissolve_pairs() {
    let mut pairs = SplitPairs::default();
    pairs.split(1, 2, Side::Right);
    pairs.split(3, 4, Side::Right);
    assert!(pairs.unsplit(2));
    assert!(!pairs.unsplit(2));
    assert_eq!(pairs.pair_of(1), None);
    pairs.retain_existing(|tab| tab != 4);
    assert_eq!(pairs.pair_of(3), None);
}

#[test]
fn ratios_are_clamped() {
    assert_eq!(clamp_ratio(0.05), MIN_RATIO);
    assert_eq!(clamp_ratio(0.95), MAX_RATIO);
    assert_eq!(clamp_ratio(f32::NAN), 0.5);
    assert_eq!(clamp_ratio(0.4), 0.4);
}

#[test]
fn divider_position_maps_to_a_ratio() {
    let area = area();
    // Usable width is 800, so the divider center at 100 + 3 + 200 is a quarter.
    assert!((ratio_at(303., area) - 0.25).abs() < 1e-6);
    assert_eq!(ratio_at(0., area), MIN_RATIO);
    assert_eq!(ratio_at(10_000., area), MAX_RATIO);
}

#[test]
fn drop_zones_split_the_area_in_halves() {
    let area = area();
    assert_eq!(drop_zone(vec2f(150., 300.), area), Some(Side::Left));
    assert_eq!(drop_zone(vec2f(850., 300.), area), Some(Side::Right));
    assert_eq!(drop_zone(vec2f(850., 150.), area), None);
}

#[test]
fn page_rects_leave_room_for_divider_and_focus_bar() {
    let (left, right) = page_rects(area(), 0.25);
    assert_eq!(left.origin(), vec2f(100., 202.));
    assert_eq!(left.size(), vec2f(200., 498.));
    assert_eq!(right.origin(), vec2f(306., 202.));
    assert_eq!(right.size(), vec2f(600., 498.));
    assert_eq!(page_rect(area(), 0.25, Side::Right), right);
}

#[test]
fn the_strip_joins_pairs_at_the_first_member() {
    let mut pairs = SplitPairs::default();
    pairs.split(4, 2, Side::Left);
    let items = strip_items(&[1, 2, 3, 4], &pairs);
    assert_eq!(
        items,
        vec![
            StripItem::Single(1),
            StripItem::Pair(SplitPair {
                left: 2,
                right: 4,
                ratio: 0.5
            }),
            StripItem::Single(3),
        ]
    );
}

#[test]
fn a_pair_whose_partner_is_elsewhere_shows_as_single() {
    let mut pairs = SplitPairs::default();
    pairs.split(1, 9, Side::Right);
    assert_eq!(
        strip_items(&[1, 2], &pairs),
        vec![StripItem::Single(1), StripItem::Single(2)]
    );
}

#[test]
fn closing_several_tabs_follows_the_strip_and_spares_pinned_ones() {
    let mut pairs = SplitPairs::default();
    // Shown as 1, 2, (4, 3), 5.
    pairs.split(3, 4, Side::Left);
    let tabs = [1, 2, 3, 4, 5];
    let close = |clicked, scope| tabs_to_close(&tabs, &pairs, clicked, scope, |tab| tab == 1);
    assert_eq!(close(2, CloseScope::Others), [4, 3, 5]);
    assert_eq!(close(4, CloseScope::ToRight), [3, 5]);
    assert_eq!(close(5, CloseScope::ToRight), Vec::<i32>::new());
    assert_eq!(close(2, CloseScope::All), [1, 2, 4, 3, 5]);
}
