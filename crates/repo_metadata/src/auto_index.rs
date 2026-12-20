#![cfg_attr(not(feature = "local_fs"), allow(dead_code))]
//! Scheduling policy for repositories indexed automatically after git detection.
//!
//! Restored sessions can detect many repositories at once; indexing all of them eagerly competes
//! with shell startup for CPU and disk. The scheduler bounds concurrency and, once focus tracking
//! is enabled, defers repositories that no focused session is using until they become focused or
//! are explicitly requested.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use warp_util::standardized_path::StandardizedPath;

/// Maximum number of detection-triggered repository indexes running at once.
pub(crate) const MAX_CONCURRENT_AUTO_INDEXES: usize = 2;

/// Directories whose presence at a repository root marks it as a non-code folder (such as a
/// note vault) that is only indexed on explicit demand.
const NON_CODE_ROOT_MARKERS: &[&str] = &[".obsidian"];

/// Returns whether `root` looks like a non-code folder that should not be indexed eagerly.
pub fn is_non_code_folder(root: &Path) -> bool {
    NON_CODE_ROOT_MARKERS
        .iter()
        .any(|marker| root.join(marker).is_dir())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AutoIndexRequest {
    /// A feature needs the index now; start it regardless of focus or concurrency.
    Required,
    /// Index only when the repository is focused (or focus tracking is disabled).
    Opportunistic {
        /// Non-code folders stay deferred even while focused.
        non_code: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AutoIndexDecision {
    StartNow,
    Queued,
    Deferred,
    AlreadyScheduled,
}

pub(crate) struct AutoIndexScheduler<H> {
    defer_unfocused: bool,
    active_paths: Vec<StandardizedPath>,
    deferred: HashMap<StandardizedPath, (H, bool)>,
    queue: VecDeque<(StandardizedPath, H)>,
    in_flight: HashSet<StandardizedPath>,
}

impl<H> Default for AutoIndexScheduler<H> {
    fn default() -> Self {
        Self {
            defer_unfocused: false,
            active_paths: Vec::new(),
            deferred: HashMap::new(),
            queue: VecDeque::new(),
            in_flight: HashSet::new(),
        }
    }
}

impl<H> AutoIndexScheduler<H> {
    pub(crate) fn defers_unfocused(&self) -> bool {
        self.defer_unfocused
    }

    pub(crate) fn enable_focus_tracking(&mut self) {
        self.defer_unfocused = true;
    }

    fn is_active(&self, root: &StandardizedPath) -> bool {
        self.active_paths.iter().any(|path| path.starts_with(root))
    }

    fn is_scheduled(&self, root: &StandardizedPath) -> bool {
        self.in_flight.contains(root) || self.queue.iter().any(|(queued, _)| queued == root)
    }

    pub(crate) fn request(
        &mut self,
        root: StandardizedPath,
        handle: H,
        request: AutoIndexRequest,
    ) -> AutoIndexDecision {
        match request {
            AutoIndexRequest::Required => {
                self.deferred.remove(&root);
                self.queue.retain(|(queued, _)| queued != &root);
                self.in_flight.insert(root);
                AutoIndexDecision::StartNow
            }
            AutoIndexRequest::Opportunistic { non_code } => {
                if self.is_scheduled(&root) {
                    return AutoIndexDecision::AlreadyScheduled;
                }
                if !self.defer_unfocused {
                    self.queue.push_back((root, handle));
                    AutoIndexDecision::Queued
                } else if !non_code && self.is_active(&root) {
                    self.deferred.remove(&root);
                    self.queue.push_front((root, handle));
                    AutoIndexDecision::Queued
                } else {
                    self.deferred.insert(root, (handle, non_code));
                    AutoIndexDecision::Deferred
                }
            }
        }
    }

    /// Replaces the focused working directories and queues any deferred code repository that
    /// contains one of them ahead of other queued work.
    pub(crate) fn set_active_paths(&mut self, paths: Vec<StandardizedPath>) {
        self.active_paths = paths;
        let promoted = self
            .deferred
            .iter()
            .filter(|(root, (_, non_code))| !*non_code && self.is_active(root))
            .map(|(root, _)| root.clone())
            .collect::<Vec<_>>();
        for root in promoted {
            if let Some((handle, _)) = self.deferred.remove(&root) {
                self.queue.push_front((root, handle));
            }
        }
    }

    /// Removes and returns a deferred or not-yet-started repository containing `path`, marking
    /// it as in flight so the caller can start it immediately.
    pub(crate) fn take_pending_for_path(
        &mut self,
        path: &StandardizedPath,
    ) -> Option<(StandardizedPath, H)> {
        let deferred_root = self
            .deferred
            .keys()
            .find(|root| path.starts_with(root))
            .cloned();
        let taken = if let Some(root) = deferred_root {
            self.deferred
                .remove(&root)
                .map(|(handle, _)| (root, handle))
        } else {
            let index = self
                .queue
                .iter()
                .position(|(root, _)| path.starts_with(root))?;
            self.queue.remove(index)
        }?;
        self.in_flight.insert(taken.0.clone());
        Some(taken)
    }

    /// Pops the next queued repository if a concurrency slot is free. `is_running` reports
    /// whether a previously started repository is still indexing.
    pub(crate) fn pop_ready(
        &mut self,
        is_running: impl Fn(&StandardizedPath) -> bool,
    ) -> Option<(StandardizedPath, H)> {
        self.in_flight.retain(|root| is_running(root));
        if self.in_flight.len() >= MAX_CONCURRENT_AUTO_INDEXES {
            return None;
        }
        let (root, handle) = self.queue.pop_front()?;
        self.in_flight.insert(root.clone());
        Some((root, handle))
    }

    pub(crate) fn finish(&mut self, root: &StandardizedPath) {
        self.in_flight.remove(root);
    }

    pub(crate) fn forget(&mut self, root: &StandardizedPath) {
        self.deferred.remove(root);
        self.queue.retain(|(queued, _)| queued != root);
        self.in_flight.remove(root);
    }

    #[cfg(test)]
    pub(crate) fn deferred_len(&self) -> usize {
        self.deferred.len()
    }

    #[cfg(test)]
    pub(crate) fn queued_len(&self) -> usize {
        self.queue.len()
    }
}

#[cfg(test)]
#[path = "auto_index_tests.rs"]
mod tests;
