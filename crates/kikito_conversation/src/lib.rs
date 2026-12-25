//! Reads what a running Claude Code session already writes to disk: which session belongs to a
//! terminal, its transcript, and the plan limits it reports. What is only on the terminal screen is
//! read from its text.
//!
//! The transcript is an internal format of Claude Code, so every reader here tolerates unknown
//! records and missing fields.

mod account;
mod archive;
mod files;
mod fork;
mod limits;
mod screen;
mod session;
mod steps;
mod transcript;
mod usage;
mod watch;

pub use account::{Account, accounts};
pub use archive::{Archive, Author, Excerpt, Found, Results};
pub use fork::{Fork, fork};
pub use limits::{
    Limits, Window, disable_limits, enable_limits, limits_enabled, limits_folder, read_limits,
    record_limits,
};
pub use screen::{Choice, Dialog, PermissionMode, dialog, permission_mode};
pub use session::{
    OpenIn, Session, SessionStatus, claude_folder, find_open_session, is_session_id,
    session_by_pid, session_for_shell, transcript_path,
};
pub use steps::{Step, StepKind, StepState, summary};
pub use transcript::{Item, Transcript, model_name};
pub use usage::{History, Row, Tokens, Total, total, totals_by};
pub use watch::{Observation, SessionWatch, Situation};
