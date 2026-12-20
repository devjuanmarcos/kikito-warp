//! Module containing helper functions for opening links within the terminal.

use std::path::PathBuf;

use url::Url;
use warpui::event::ModifiersState;
use warpui::platform::OperatingSystem;

use crate::terminal::TerminalModel;
use crate::terminal::model::index::Point;
use crate::terminal::model::terminal_model::WithinModel;

/// Returns a string denoting the keybinding to directly open a link.
pub fn directly_open_link_keybinding_string() -> &'static str {
    match OperatingSystem::get() {
        OperatingSystem::Mac => "Cmd +",
        OperatingSystem::Linux | OperatingSystem::Windows => "Ctrl +",
        OperatingSystem::Other(_) => "Middle",
    }
}

/// Returns true if a link should directly be opened (instead of showing a tooltip) given the
/// current [`ModifiersState`].
///
/// NOTE this is platform dependent: On MacOS links can be directly opened via `cmd+click`, on
/// Linux/Windows they are opened via `ctrl+click`.
pub fn should_directly_open_link(modifiers: &ModifiersState) -> bool {
    match OperatingSystem::get() {
        OperatingSystem::Mac => modifiers.cmd,
        OperatingSystem::Linux | OperatingSystem::Windows => modifiers.ctrl,
        // On platforms other than MacOS, Linux, and Windows, accept both cmd and ctrl.
        OperatingSystem::Other(_) => modifiers.cmd || modifiers.ctrl,
    }
}

/// Returns true if a click with `modifiers` at `position` opens a terminal link in Warp.
///
/// Such a click must not also be reported to a program that tracks the mouse: full-screen TUIs
/// like Claude Code open links themselves on a Ctrl/Alt-click, so reporting it would dispatch the
/// link a second time through the program's own opener.
pub fn is_link_open_click(
    model: &TerminalModel,
    position: &WithinModel<Point>,
    modifiers: &ModifiersState,
) -> bool {
    should_directly_open_link(modifiers)
        && (model.hyperlink_at_point(position).is_some() || model.url_at_point(position).is_some())
}

/// Where a link clicked in terminal output should be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkOpenTarget {
    /// A web or mail URL for the system's default handler.
    Url(String),
    /// An absolute local path decoded from a `file:` URL.
    LocalPath(PathBuf),
}

/// Decides how a link target from terminal output may be opened, or returns `None` if it must
/// not be handed to the OS at all.
///
/// Targets come from untrusted program output. Anything that is neither a URL with an
/// allowlisted scheme nor an absolute local path is rejected, because the OS shell resolves
/// other strings against Warp's own working directory (`C:\Windows\System32` when Windows
/// launches the app) or dispatches them to arbitrary protocol handlers.
pub fn link_open_target(uri: &str) -> Option<LinkOpenTarget> {
    let url = Url::parse(uri.trim()).ok()?;
    match url.scheme() {
        "http" | "https" => url
            .host_str()
            .is_some_and(|host| !host.is_empty())
            .then(|| LinkOpenTarget::Url(url.as_str().to_owned())),
        "mailto" => (!url.path().is_empty()).then(|| LinkOpenTarget::Url(url.as_str().to_owned())),
        "file" => {
            if url.host_str().is_some_and(|host| host != "localhost") {
                return None;
            }
            let path = url.to_file_path().ok()?;
            path.is_absolute()
                .then_some(LinkOpenTarget::LocalPath(path))
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "links_tests.rs"]
mod tests;
