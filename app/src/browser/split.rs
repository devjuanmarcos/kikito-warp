//! Split view of the project browser: two tabs of a group shown side by side, joined in the tab
//! strip. Generic over the tab identifier so the rules can be tested without browser metadata.

use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::{Vector2F, vec2f};

pub(crate) const MIN_RATIO: f32 = 0.2;
pub(crate) const MAX_RATIO: f32 = 0.8;
pub(crate) const DIVIDER_WIDTH: f32 = 6.;
/// Strip above each half that marks the half the toolbar is following.
pub(crate) const FOCUS_BAR_HEIGHT: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
}

impl Side {
    pub(crate) fn opposite(self) -> Self {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SplitPair<T> {
    pub(crate) left: T,
    pub(crate) right: T,
    /// Share of the page area given to the left half.
    pub(crate) ratio: f32,
}

impl<T: Copy + Eq> SplitPair<T> {
    pub(crate) fn contains(&self, tab: T) -> bool {
        self.left == tab || self.right == tab
    }

    pub(crate) fn side_of(&self, tab: T) -> Option<Side> {
        if self.left == tab {
            Some(Side::Left)
        } else if self.right == tab {
            Some(Side::Right)
        } else {
            None
        }
    }

    pub(crate) fn partner(&self, tab: T) -> Option<T> {
        self.side_of(tab).map(|side| self.tab(side.opposite()))
    }

    pub(crate) fn tab(&self, side: Side) -> T {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SplitPairs<T> {
    pairs: Vec<SplitPair<T>>,
}

impl<T> Default for SplitPairs<T> {
    fn default() -> Self {
        Self { pairs: Vec::new() }
    }
}

impl<T: Copy + Eq> SplitPairs<T> {
    pub(crate) fn pair_of(&self, tab: T) -> Option<&SplitPair<T>> {
        self.pairs.iter().find(|pair| pair.contains(tab))
    }

    /// Puts `dropped` on `side` next to `anchor`. Either tab leaves the pair it was in. A drop of
    /// the anchor itself only moves it when it is already paired.
    pub(crate) fn split(&mut self, anchor: T, dropped: T, side: Side) -> bool {
        if anchor == dropped {
            return self.move_to_side(dropped, side);
        }
        let ratio = self
            .pair_of(anchor)
            .filter(|pair| pair.contains(dropped))
            .map_or(0.5, |pair| pair.ratio);
        self.pairs
            .retain(|pair| !pair.contains(anchor) && !pair.contains(dropped));
        let (left, right) = match side {
            Side::Left => (dropped, anchor),
            Side::Right => (anchor, dropped),
        };
        self.pairs.push(SplitPair { left, right, ratio });
        true
    }

    pub(crate) fn move_to_side(&mut self, tab: T, side: Side) -> bool {
        let Some(pair) = self.pairs.iter_mut().find(|pair| pair.contains(tab)) else {
            return false;
        };
        if pair.side_of(tab) != Some(side) {
            std::mem::swap(&mut pair.left, &mut pair.right);
            pair.ratio = clamp_ratio(1. - pair.ratio);
        }
        true
    }

    pub(crate) fn unsplit(&mut self, tab: T) -> bool {
        let before = self.pairs.len();
        self.pairs.retain(|pair| !pair.contains(tab));
        self.pairs.len() != before
    }

    pub(crate) fn set_ratio(&mut self, tab: T, ratio: f32) {
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.contains(tab)) {
            pair.ratio = clamp_ratio(ratio);
        }
    }

    /// Drops every pair with a tab that no longer exists.
    pub(crate) fn retain_existing(&mut self, exists: impl Fn(T) -> bool) {
        self.pairs
            .retain(|pair| exists(pair.left) && exists(pair.right));
    }
}

pub(crate) fn clamp_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(MIN_RATIO, MAX_RATIO)
    } else {
        0.5
    }
}

/// Ratio that puts the divider's center at `x` inside `area`.
pub(crate) fn ratio_at(x: f32, area: RectF) -> f32 {
    let usable = area.width() - DIVIDER_WIDTH;
    if usable <= 0. {
        return 0.5;
    }
    clamp_ratio((x - area.origin_x() - DIVIDER_WIDTH / 2.) / usable)
}

/// The half of the page area a dragged tab would land in, if the point is over the area.
pub(crate) fn drop_zone(point: Vector2F, area: RectF) -> Option<Side> {
    if !area.contains_point(point) {
        return None;
    }
    Some(if point.x() < area.center().x() {
        Side::Left
    } else {
        Side::Right
    })
}

/// Bounds of the left and right pages: the halves beside the divider below their focus bars.
pub(crate) fn page_rects(area: RectF, ratio: f32) -> (RectF, RectF) {
    let usable = (area.width() - DIVIDER_WIDTH).max(0.);
    let left_width = usable * clamp_ratio(ratio);
    let right_width = usable - left_width;
    let top = area.origin_y() + FOCUS_BAR_HEIGHT;
    let height = (area.height() - FOCUS_BAR_HEIGHT).max(0.);
    let left = RectF::new(vec2f(area.origin_x(), top), vec2f(left_width, height));
    let right = RectF::new(
        vec2f(area.origin_x() + left_width + DIVIDER_WIDTH, top),
        vec2f(right_width, height),
    );
    (left, right)
}

pub(crate) fn page_rect(area: RectF, ratio: f32, side: Side) -> RectF {
    let (left, right) = page_rects(area, ratio);
    match side {
        Side::Left => left,
        Side::Right => right,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum StripItem<T> {
    Single(T),
    Pair(SplitPair<T>),
}

/// Tab strip entries in tab order, with both tabs of a pair joined at the first one's place.
pub(crate) fn strip_items<T: Copy + Eq>(tabs: &[T], pairs: &SplitPairs<T>) -> Vec<StripItem<T>> {
    let mut items = Vec::with_capacity(tabs.len());
    let mut emitted: Vec<T> = Vec::new();
    for &tab in tabs {
        if emitted.contains(&tab) {
            continue;
        }
        match pairs.pair_of(tab) {
            Some(pair)
                if pair
                    .partner(tab)
                    .is_some_and(|partner| tabs.contains(&partner)) =>
            {
                emitted.extend([pair.left, pair.right]);
                items.push(StripItem::Pair(*pair));
            }
            Some(_) | None => items.push(StripItem::Single(tab)),
        }
    }
    items
}

/// Tabs a "close several" menu entry closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CloseScope {
    /// Every tab except the clicked one and the pinned ones.
    Others,
    /// The unpinned tabs after the clicked one, as the strip shows them.
    ToRight,
    All,
}

pub(crate) fn tabs_to_close<T: Copy + Eq>(
    tabs: &[T],
    pairs: &SplitPairs<T>,
    clicked: T,
    scope: CloseScope,
    pinned: impl Fn(T) -> bool,
) -> Vec<T> {
    let shown = strip_items(tabs, pairs)
        .into_iter()
        .flat_map(|item| match item {
            StripItem::Single(tab) => vec![tab],
            StripItem::Pair(pair) => vec![pair.left, pair.right],
        });
    match scope {
        CloseScope::Others => shown
            .filter(|tab| *tab != clicked && !pinned(*tab))
            .collect(),
        CloseScope::ToRight => shown
            .skip_while(|tab| *tab != clicked)
            .skip(1)
            .filter(|tab| !pinned(*tab))
            .collect(),
        CloseScope::All => shown.collect(),
    }
}

#[cfg(test)]
#[path = "split_tests.rs"]
mod tests;
