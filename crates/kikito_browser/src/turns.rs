//! Which tool calls may run at the same time.
//!
//! Subagents share one server, so a long call of one must not hold the others. Calls on the same
//! page still run in the order they arrived.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// What a call touches.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Needs {
    /// Runs alone among the calls that arrived before and after it.
    pub(crate) everything: bool,
    /// Tools outside the browser, which keep their arrival order among themselves.
    pub(crate) other_tools: bool,
    /// Makes another page the current one.
    pub(crate) opens: bool,
    /// Names no page, so it goes to whichever is current.
    pub(crate) follows: bool,
    /// Pages named by id.
    pub(crate) pages: BTreeSet<String>,
    touches_current: bool,
}

impl Needs {
    pub(crate) fn everything() -> Self {
        Self {
            everything: true,
            ..Self::default()
        }
    }

    /// Whether this call has to run after `earlier`, which arrived first.
    fn waits_for(&self, earlier: &Self) -> bool {
        self.everything
            || earlier.everything
            || self.other_tools && earlier.other_tools
            || self.follows && earlier.opens
            || self.touches_current && earlier.touches_current
            || !self.pages.is_disjoint(&earlier.pages)
    }

    fn may_change_current(&self) -> bool {
        self.opens || self.everything
    }
}

#[derive(Default)]
struct Calls {
    next: u64,
    /// Calls that have not finished, in arrival order.
    unfinished: Vec<(u64, Needs)>,
}

#[derive(Default)]
pub(crate) struct Queue {
    calls: Mutex<Calls>,
    finished: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Calls> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes a place in line. `current` is the current page at this moment.
    pub(crate) fn enter(&self, mut needs: Needs, current: Option<String>) -> Turn<'_> {
        let mut calls = self.lock();
        let settled = !calls
            .unfinished
            .iter()
            .any(|(_, earlier)| earlier.may_change_current());
        let page = current.clone().filter(|_| needs.follows && settled);
        needs.pages.extend(page.clone());
        needs.touches_current = needs.follows
            || current
                .as_ref()
                .is_some_and(|current| needs.pages.contains(current));
        let id = calls.next;
        calls.next += 1;
        calls.unfinished.push((id, needs));
        Turn {
            queue: self,
            id,
            page,
        }
    }
}

/// A place in line, given up when dropped.
pub(crate) struct Turn<'a> {
    queue: &'a Queue,
    id: u64,
    page: Option<String>,
}

impl Turn<'_> {
    /// Waits for the calls this one depends on.
    pub(crate) fn wait(&self) {
        let mut calls = self.queue.lock();
        while self.is_blocked(&calls) {
            calls = self
                .queue
                .finished
                .wait(calls)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn is_blocked(&self, calls: &Calls) -> bool {
        let Some(place) = calls.unfinished.iter().position(|(id, _)| *id == self.id) else {
            return false;
        };
        let (_, needs) = &calls.unfinished[place];
        calls.unfinished[..place]
            .iter()
            .any(|(_, earlier)| needs.waits_for(earlier))
    }

    /// The page that was current when the call arrived, when the call goes by it.
    pub(crate) fn page(&self) -> Option<String> {
        self.page.clone()
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.queue
            .lock()
            .unfinished
            .retain(|(id, _)| *id != self.id);
        self.queue.finished.notify_all();
    }
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;
