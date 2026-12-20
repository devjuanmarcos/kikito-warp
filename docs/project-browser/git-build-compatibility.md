# Git compatibility cases required by the app build

The browser-feature app check reproduced two pre-existing non-exhaustive matches introduced
by the Git diff work already present in this checkout. These compatibility edits are recorded
separately from the browser implementation:

- `app/src/ai/agent_sdk/driver/output.rs`: `CodeSource::GitDiff` does not add a file-path attribute
  to an agent code fence, consistent with `CodeSource::path()` returning `None` for diff sources.
  The code payload is still written by the existing code-fence branch.
- `app/src/workspace/view/vertical_tabs.rs`: `IPaneType::GitDiff` uses the existing `CodeDiff`
  presentation (summary kind, description and icon). Both variants remain explicit, including
  the native-only cfg of `GitDiff`.

The unused `ParentElement` import in `git_diff_view.rs` was removed. The unused diff-parser
re-export was reduced to `parse_unified_diff`, gated to tests where it is used. Parser
implementations and their callers remain intact.

No Git commands, persistence representations or diff content are changed by these compatibility edits.
The final app check is recorded in `target/project-browser-app-persistence-final-check.log`.

The app Clippy check also found three existing Git-panel lints in `workspace/view.rs`:
the hover comparison now uses `is_none_or` rather than negating `is_some_and`, and two menu
widths use Clippy's shorter decimal spellings. Before applying those spellings, conversion to
`f32` was checked bit for bit: `270.484375`/`270.484_38` and `210.421875`/`210.421_88` are identical
single-precision values. These edits preserve both the condition and the rendered menu widths.
