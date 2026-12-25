//! Working copies (git worktrees) of a project. Everything here blocks; run it off the UI thread.

mod clean;
mod compare;
mod folders;
mod git;
mod join;
mod list;
mod prepare;
mod saved;

pub use clean::{Cleaned, Inspection, clean, forget, inspect};
pub use compare::{Comparison, FileChange, NewCommit, compare};
pub use folders::is_inside;
pub use join::{Joined, abort_target, bring_target, commit_all, join, undo_join};
pub use list::{CopyState, Overview, WorkingCopy, read};
pub use prepare::{IgnoredFile, Plan, Start, bring, create, plan};
pub use saved::{Restored, SavedCopy, discard, restore};

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
