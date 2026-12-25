//! When hidden browser pages are suspended or released. Each renderer process costs memory and
//! CPU for as long as its page exists, even while nothing shows it.

use std::time::Duration;

/// A hidden page keeps running this long, so quick tab switches never pay for a resume.
pub(super) const SUSPEND_AFTER: Duration = Duration::from_secs(5);
/// A page hidden this long is closed; selecting its tab again reloads the tab's URL.
pub(super) const RETIRE_AFTER: Duration = Duration::from_secs(10 * 60);
/// Pages of a project that is neither selected nor presented by a pane are closed sooner.
pub(super) const RETIRE_UNSELECTED_AFTER: Duration = Duration::from_secs(60);
/// How often pages that cannot be released right now are looked at again.
pub(super) const RECHECK_BUSY_AFTER: Duration = Duration::from_secs(60);
/// How long after an agent's last use a page goes on running while nothing shows it.
pub(super) const AGENT_LEASE: Duration = Duration::from_secs(5 * 60);
const MIN_CHECK_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug)]
pub(super) struct PageSnapshot<K> {
    pub(super) key: K,
    /// `None` while the page is shown or waiting to be revealed.
    pub(super) hidden_for: Option<Duration>,
    /// A suspension was requested since the page was last shown.
    pub(super) suspend_requested: bool,
    /// The owning project is selected or presented by an attached pane, or the page is an agent's.
    pub(super) project_active: bool,
    /// Agent work, playing audio, or unsaved navigation would be lost by suspending or closing.
    pub(super) busy: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PageAction {
    Suspend,
    Retire,
}

fn retire_after<K>(page: &PageSnapshot<K>) -> Duration {
    if page.project_active {
        RETIRE_AFTER
    } else {
        RETIRE_UNSELECTED_AFTER
    }
}

pub(super) fn plan<K: Copy>(pages: &[PageSnapshot<K>]) -> Vec<(K, PageAction)> {
    pages
        .iter()
        .filter(|page| !page.busy)
        .filter_map(|page| {
            let hidden_for = page.hidden_for?;
            if hidden_for >= retire_after(page) {
                Some((page.key, PageAction::Retire))
            } else if hidden_for >= SUSPEND_AFTER && !page.suspend_requested {
                Some((page.key, PageAction::Suspend))
            } else {
                None
            }
        })
        .collect()
}

/// Delay until [`plan`] may have something new to do, or `None` when every page is shown.
pub(super) fn next_check<K>(pages: &[PageSnapshot<K>]) -> Option<Duration> {
    pages
        .iter()
        .filter_map(|page| {
            let hidden_for = page.hidden_for?;
            if page.busy {
                return Some(RECHECK_BUSY_AFTER);
            }
            let retire = retire_after(page).saturating_sub(hidden_for);
            let suspend =
                (!page.suspend_requested).then(|| SUSPEND_AFTER.saturating_sub(hidden_for));
            Some(suspend.map_or(retire, |suspend| suspend.min(retire)))
        })
        .min()
        .map(|delay| delay.max(MIN_CHECK_DELAY))
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
