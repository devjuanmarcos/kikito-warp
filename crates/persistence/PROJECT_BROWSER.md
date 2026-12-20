# Browser metadata adapter

Enable `persistence/project-browser` for the native SQLite adapter. The standard embedded
migrations include `2026-11-30-000000_create_project_browser`; no separate database or migration
runner is introduced.

`project_browser::load` restores a validated `BrowserModel`. `save` accepts its complete durable
snapshot, validates it, then atomically replaces one row. Call it on the existing persistence
worker, within the same transaction as related workspace mutations when necessary. A caller may
roll back the write. Database and validation errors propagate without clearing existing metadata.

The global browser coordinator must be the sole owner of this state. Independent terminal writers
must submit operations to that coordinator: saving independently loaded snapshots could overwrite
another terminal's changes. This API does not implement multi-process coordination.

The versioned JSON payload preserves the model's tab order and selected IDs without introducing
SQL ordering or UUID conversion semantics. It stores no cookies, credentials, CDP targets, grants
or leases. Site data remains in the engine's global profile. Project deletion must remove the
project from the model and save the resulting snapshot in the workspace transaction; it must not
delete that profile.

The app's optional `project-browser` feature reads metadata during GUI restoration and sends
snapshot writes through its existing SQLite writer. The asynchronous acknowledgement reports
queue shutdown and storage failures. Headless restore scopes skip this metadata.

Workspace project/organization deletion removes the affected groups in the same transaction.
`save_for_projects` rejects snapshots containing a deleted project; the caller must read the
live project IDs within that transaction. This prevents an older queued snapshot from recreating
groups after workspace deletion. Native controller closure and coordinator updates on project
deletion are still pending, as are automatic writes on native navigation and the browser UI.

```powershell
cargo test -p persistence --features project-browser project_browser::tests -j2
cargo clippy -p persistence --all-targets --features project-browser -j2 -- -D warnings
```
