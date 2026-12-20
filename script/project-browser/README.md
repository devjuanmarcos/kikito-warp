# Browser host P0

This probe embeds WebView2 pages in a real WarpUI window. It exercises the host used by the planned
project browser, independently of the main application's current Git implementation work.

Build on Windows:

```powershell
cargo build -p warpui --example project_browser --features project-browser -j 2
```

Run the automated local-only smoke test:

```powershell
cd script/project-browser
npm ci --ignore-scripts --no-audit --no-fund
npm run smoke
```

An optional executable path may be passed to `node smoke.mjs`. The test starts its own HTTP server,
allocates a loopback CDP port, launches the probe with a fresh profile, and tests two native pages.
It signs in to a synthetic account, observes the cookie and localStorage from the other page,
checks independent navigation, closes the host through its normal window-close path, and launches
it again with the same profile. It then checks persistence and a direct CDP Runtime command.
Playwright is pinned in `package-lock.json`; no browser download or personal Opera profile is used.

Logs, result JSON, screenshots and the synthetic profile are retained under
`target/project-browser-evidence/run-*`. A failing startup or assertion produces a nonzero exit.
The raw CDP port is a probe facility, enabled only by an explicit `--cdp-port` argument. It does not
provide the scoped, authenticated gateway required for production agent automation.

For a manual probe, omit `--cdp-port` unless protocol inspection is needed:

```powershell
./target/debug/examples/project_browser.exe --url https://example.com --url https://example.com
```

The default persistent profile is `target/project-browser-profile` relative to the checkout.
`--profile-dir` accepts an absolute path. Use a dedicated probe profile, never a running browser's
profile. HTTP(S) and `about:blank` are the supported initial navigation schemes.

This is not the finished project-browser feature. Remaining gates include Google/Facebook and
third-party OAuth, popup ownership, native overlay/focus/DPI/accessibility, project and terminal
identity, target-scoped CDP, restoration metadata, settings and the user-facing browser pane.

The experimental `--composed` mode uses a shared DirectComposition tree and forces the probe's
renderer preference to DX12. The UI surface sits above the browser visuals. The probe forwards
plain left-button clicks to the page under the pointer and consumes clicks on its WarpUI overlay.
This is a diagnostic bridge, not a complete viewport input implementation: drag/capture across
window boundaries, modifiers, other buttons, pixel-precise scrolling, cursor, focus traversal out of the page and
keyboard accelerators remain pending. Clicking the header or overlay returns native keyboard
focus to the owning host window.
The visual probe leaves the page area transparent rather than implementing a hole through an
existing application's painted backgrounds.

```powershell
node script/project-browser/smoke.mjs --composed
node script/project-browser/composition.mjs --composed
node script/project-browser/composition.mjs --composed --input
```

The composition check captures the actual host client area with a temporary PowerShell helper,
including the UI overlay. It needs an interactive desktop and a foreground probe window. Its
synthetic green page and magenta host markers provide independent physical-pixel controls.
`overlay-visible` proves only overlay visibility; `overlay-occluded` fails that subgate;
`inconclusive` reports capture/readiness issues without blaming the renderer. Inspect `host.png`
and `result.json` under `target/project-browser-composition/run-*`. Other composition gates remain.

`--input` additionally launches two pages and uses Win32 `SendInput` to click their physical host
coordinates. It asserts page-relative coordinates, one WarpUI overlay click without a page click,
and no page click from the header. Playwright observes the DOM counters; it does not generate
these clicks. The helper refuses input if the probe is not foreground or coordinates are outside
its client area. The test also types independently into both pages, verifies host key reception
after header/overlay clicks without page keydown, resumes Unicode typing in the first page, and
uses Backspace, Tab and Enter to edit/navigate/activate controls. `type-host.ps1` observes the
foreground window without changing focus and uses SendInput Unicode or virtual keys. Playwright
only observes the results. This currently exercises a 1280×800 client at scale 1; it is not proof
of IME, accessibility, drag capture, tabbing out of a webview, accelerators or other monitor scales.

`BrowserInputSurface` forwards native hover/leave and line-wheel events using the painted child's
position, clipping and z-index. Its ancestors must continue dispatching pointer observations when
an overlay handles them; the probe explicitly uses a broadcast Stack. The page is retained through
`Rc`, and hover/fractional wheel state survives element reconstruction. It does not implement the
production pane's geometry, clipping or input capture by itself.

The input test moves physically between pages and the overlay, then checks DOM enter/leave state.
It checks vertical scrolling in both directions, positive horizontal wheel direction, and absence
of wheel events on the other page or through the UI. It waits for observed hover before injecting
wheel input, and for smooth scrolling to settle before comparing positions. Rapid move-and-wheel
without that precondition remains a separate gate. Native wheel input uses Win32 SendInput;
pointer positioning uses SetCursorPos. Playwright only observes DOM events and scroll offsets.

The current strict input run fails on returning to a previously used pointer coordinate;
the spatial-input gate remains open. See `docs/project-browser/input-gate.md` for the exact
sequence and evidence. Earlier successful wheel observations do not approve the current gate.

For the maintained pointer diagnostic, use `composition.mjs --composed --pointer-only`.
It exercises the same pointer sequence without the earlier click/keyboard checks and reports
`mode: pointer-only`; it cannot approve the full input gate. `input-check-failed` identifies
a functional failure after input checks start; `inconclusive` is retained for startup/capture
failures and explicit helper refusals when the probe is not foreground. The latter include
`reason: foreground-unavailable`. Both classifications retain a nonzero exit code.
Run `node --test script/project-browser/diagnostics.test.mjs` from the repository root to check
that foreground refusals cannot approve the gate or hide functional assertions.

For native ancestor clipping, run `composition.mjs --composed --native-clip`. This visual-only
mode places a green page above a blue page, clips the green page to a 640x600 parent, and keeps
the UI translucent outside that region. It asserts the full DOM viewport and the right/bottom
underlay pixels. It rejects input-check flags and performs no pointer or keyboard injection.
See `docs/project-browser/native-viewport.md` for evidence and remaining gates.
The result includes the phase and mode, and failure diagnostics include DOM mousemove events.

Native target identities are reported by the probe through its controller API. The smoke maps
Playwright pages by target ID rather than URL, including a third launch with two equal URLs.
`powershell.exe -NoProfile -File script/project-browser/identity-no-port.ps1` additionally checks
two distinct targets without a debug-port argument, no TCP listener on the native browser
process at the observation point, and graceful shutdown. This requires Get-NetTCPConnection.
These probes use dedicated profiles and do not implement the production scoped CDP gateway.

The probe reserves a runtime attachment in BrowserModel before creating each native controller,
then registers its target ID using that generation. Failed attachment cancels the reservation
and drops the newly created controller. The registry rejects stale completion or document events
after moving/closing/recreating a tab and does not persist native bindings. See
`docs/project-browser/runtime-bindings.md`; draining already-issued commands and closing retired
controllers remain host responsibilities. Raw probe CDP bypasses these model guards.

The model now tracks issued operations until their native completion, including after lease
revocation or metadata removal. Before readiness, the probe verifies each bound target using a
tracked native query, completes its command token and releases the temporary lease. Both smoke
and no-port checks require `commands_drained: true`. See `docs/project-browser/command-drain.md`.
The Windows coordinator now owns this lifecycle through an internal API. The production
gateway and physical input path still need integration; client cancellation must not be
confused with completion of native work.


The probe now uses the same NativeBrowserRuntime adapter as the Windows coordinator.
It additionally polls a real native CDP query to Pending before retiring each controller,
awaits that retained controller query, acknowledges its model token, verifies explicit close,
and recreates the tab with a new runtime generation. Both smoke and no-port checks require
`native_retirement_verified: true`. It also checks that retired target IDs disappear from the debugging endpoint. This
deliberately controls the acknowledgement point; it does not simulate a renderer crash
or prove all CDP operations have drained. The app
coordinator integration remains an internal API; no complete browser pane or agent gateway
is available yet. See `docs/project-browser/native-lifecycle.md` for limits and validation.
