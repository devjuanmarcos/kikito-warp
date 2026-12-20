# Project browser model

This crate owns browser group metadata and page-control policy. It has no GUI, network listener,
filesystem storage or browser engine. Native profile data is owned by the runtime separately.

A session is identified by its existing project ID and optional terminal UUID. A manual browser
group and two terminal groups in the same project are distinct. Ensuring the same identity returns
the same group; changing focus does not participate in selection.

Agents enumerate only owned or explicitly shared tabs. A page has at most one write lease.
Disconnect, revoked sharing, page closure and human takeover invalidate the relevant leases.
Human takeover must be paired with cancellation/draining of already-issued engine commands by the
runtime adapter; this model can reject queued commands but cannot retract a CDP command already
accepted by Chromium.

`snapshot` contains versioned groups, tab order, selected page and page metadata. `restore` validates
IDs, ownership, URLs and zoom and reconstructs the model without grants or leases. Writing that
snapshot through the application's persistence layer and reconciling native targets remain the
adapter's responsibility. Cookies and credentials are never copied into the snapshot.

The model is trusted application state, not authentication of arbitrary local callers. The control
plane must authorize user-only operations and provide the caller's resolved session identity. It
must not expose global snapshots or substitute the focused terminal for that identity.

Committed document events update URL/title through `update_document`; selection, order, pin and
zoom remain durable metadata. Shared access does not make a tab selectable as an owned tab in
another group's stored selection. `move_tab_as_user` transfers the tab to an existing group,
repairs the source selection and preserves a destination selection when present. It clears old
leases and sharing grants while preserving a human-control pause. The runtime must drain already
issued commands before making that transfer effective. No profile or site-data operation occurs.

Validation:

```powershell
cargo test -p project_browser -j 2
cargo clippy -p project_browser --all-targets -j 2 -- -D warnings
```

The property tests use 64 cases per property with seed `20261130`. Their bounded inputs cover
metadata roundtrips and sequences of lease acquisition, disconnect and human takeover. The
four-agent example covers terminals in both the same and different projects.
