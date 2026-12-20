# RustChrome attribution

Upstream: https://github.com/RustChrome/RustChrome

Revision: `7609154ac78846abf0838f3a6ac215c43f4c7332`

License: MIT; original notice preserved in `LICENSE` alongside this file.

`crates/project_browser/src/omnibox.rs` adapts the search-engine table, template selection,
query encoding and address/search flow from `crates/rc-core/src/lib.rs`.
The Kikito adaptation returns parsed URLs, leaves blank input unchanged, applies the existing
navigation policy, and uses HTTP for implicit localhost/loopback development addresses.
Explicit HTTP/HTTPS addresses retain their chosen scheme.

`crates/warpui/src/windowing/winit/browser_events.rs` adapts the source/title/history and
navigation callback registration pattern from `crates/rc-windows/src/app.rs`. The Kikito
adaptation coalesces state for asynchronous consumption, retains registration tokens for
cleanup, and rejects obsolete navigation completions. This integration is still in progress.

The upstream repository was cloned into the ignored local directory `target/upstream/RustChrome`
for source inspection. That checkout is not a runtime dependency or shipped component.
No upstream profile-clearing behavior or private-session default is incorporated.
