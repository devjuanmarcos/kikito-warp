use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::Arc;

use ai::workspace::WorkspaceMetadata;
use chrono::{Local, Utc};
use cloud_object_persistence::to_cloud_object_permissions;
use diesel::connection::SimpleConnection;
use pathfinder_geometry::rect::RectF;
use pathfinder_geometry::vector::Vector2F;
use warp_core::features::FeatureFlag;
use warp_graphql::scalars::time::ServerTimestamp;

use super::{
    app_database_file_path, database_file_path_for_current_scope, database_file_path_for_scope,
    decode_path, deduplicate_events, encode_path, get_all_codebase_index_metadata,
    read_sqlite_data, reconnect_writer, save_app_state, save_codebase_index_metadata, schema, setup_database,
    start_writer,
};
use crate::app_state::{
    AppState, CodePaneSnapShot, CodePaneTabSnapshot, LeafContents, LeafSnapshot, PaneNodeSnapshot,
    TabGroupSnapshot, TabSnapshot, TerminalPaneSnapshot, WindowSnapshot,
};
use crate::auth::UserUid;
use crate::cloud_object::{CloudObjectPermissions, Owner};
use crate::code::editor_management::CodeSource;
use crate::notebooks::{CloudNotebook, CloudNotebookModel};
use crate::persistence::model::ObjectPermissions;
use crate::persistence::{
    BlockCompleted, ModelEvent, PersistedDataScope, PersistenceScope, StartedCommandMetadata,
};
use crate::server::ids::{ClientId, ServerId};
use crate::tab::SelectedTabColor;
use crate::terminal::ShellLaunchData;
use crate::terminal::model::block::SerializedBlock;
use crate::terminal::model::session::SessionId;
use crate::themes::theme::AnsiColorIdentifier;
use crate::workspace::tab_group::TabGroupId;
use crate::workspaces::team::{MembershipRole, Team, TeamMember};
use crate::workspaces::user_profiles::UserProfileWithUID;
use crate::workspaces::workspace::Workspace;

#[test]
fn app_scope_database_path_matches_app_database_path() {
    assert_eq!(
        database_file_path_for_scope(&PersistenceScope::App),
        app_database_file_path()
    );
}

#[test]
fn tui_scope_database_path_is_tui_subdirectory_of_app_database_dir() {
    let tui_path = database_file_path_for_scope(&PersistenceScope::Tui);
    let app_path = database_file_path_for_scope(&PersistenceScope::App);

    assert_ne!(tui_path, app_path);
    assert_eq!(
        tui_path,
        warp_core::paths::tui_state_dir().join("warp.sqlite")
    );

    // The TUI database lives in a `tui` subdirectory of the same base
    // directory that holds the GUI database, so the two front-ends never
    // share (or migrate) each other's database.
    let tui_dir = tui_path
        .parent()
        .expect("TUI database path should have a parent");
    assert_eq!(tui_dir.file_name(), Some(OsStr::new("tui")));
    assert_eq!(tui_dir.parent(), app_path.parent());
}

#[test]
fn database_path_for_current_scope_defaults_to_app_scope() {
    // Unit tests never call `persistence::initialize`, so the process-wide
    // scope defaults to `App` and ad-hoc read-only connections resolve to
    // the GUI database. (nextest runs each test in its own process, so no
    // other test can have set the scope.)
    assert_eq!(
        database_file_path_for_current_scope(),
        app_database_file_path()
    );
}

#[test]
fn remote_server_daemon_scope_database_path_uses_identity_data_dir() {
    let path = database_file_path_for_scope(&PersistenceScope::RemoteServerDaemon {
        identity_key: "user@example.com/ssh host".to_string(),
    });
    let expected_data_dir =
        remote_server::setup::remote_server_daemon_data_dir("user@example.com/ssh host");

    assert!(path.is_absolute());
    assert_eq!(
        path,
        PathBuf::from(shellexpand::tilde(&expected_data_dir).into_owned()).join("warp.sqlite")
    );
}

#[test]
fn remote_server_daemon_scope_database_path_handles_empty_identity_key() {
    let path = database_file_path_for_scope(&PersistenceScope::RemoteServerDaemon {
        identity_key: String::new(),
    });
    let expected_data_dir = remote_server::setup::remote_server_daemon_data_dir("");

    assert_eq!(
        path,
        PathBuf::from(shellexpand::tilde(&expected_data_dir).into_owned()).join("warp.sqlite")
    );
}

#[cfg(unix)]
#[test]
fn remote_server_daemon_database_permissions_are_owner_only() {
    use std::fs::Permissions;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let daemon_dir = tempdir.path().join("daemon");
    let database_path = daemon_dir.join("warp.sqlite");

    std::fs::create_dir_all(&daemon_dir).expect("daemon dir should be created");
    std::fs::set_permissions(&daemon_dir, Permissions::from_mode(0o755))
        .expect("daemon dir permissions should be set");
    std::fs::write(&database_path, b"").expect("database file should be created");
    std::fs::set_permissions(&database_path, Permissions::from_mode(0o644))
        .expect("database file permissions should be set");

    super::ensure_owner_only_dir(&daemon_dir).expect("daemon dir should be owner-only");
    super::ensure_owner_only_file(&database_path).expect("database file should be owner-only");

    assert_eq!(daemon_dir.metadata().unwrap().mode() & 0o777, 0o700);
    assert_eq!(database_path.metadata().unwrap().mode() & 0o777, 0o600);
}

fn test_codebase_metadata(path: &str) -> WorkspaceMetadata {
    WorkspaceMetadata {
        path: PathBuf::from(path),
        navigated_ts: Some(Utc::now()),
        modified_ts: None,
        queried_ts: None,
    }
}

#[test]
fn sqlite_read_restores_app_state_and_codebase_metadata() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    save_app_state(&mut conn, &app_state).expect("app state should save");

    let metadata = test_codebase_metadata("/tmp/remote-repo");
    save_codebase_index_metadata(&mut conn, metadata.clone())
        .expect("codebase index metadata should save");
    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("persisted data should load");
    let restored_app_state = restored
        .app_state
        .expect("app state should be present for the full scope");
    assert_eq!(restored_app_state.windows.len(), 1);
    assert_eq!(restored.codebase_indices.len(), 1);
    assert_eq!(restored.codebase_indices[0].path, metadata.path);
}

/// Mirrors `init_db(&PersistenceScope::Tui)` in an isolated tempdir: the TUI
/// database lives in a `tui/` subdirectory, runs the same migrations, and
/// round-trips a write+read using the TUI's `PersistedDataScope`.
#[test]
fn tui_database_in_tui_subdirectory_round_trips_data() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("tui").join("warp.sqlite");
    std::fs::create_dir_all(
        database_path
            .parent()
            .expect("database path should have a parent"),
    )
    .expect("tui subdirectory should be created");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let metadata = test_codebase_metadata("/tmp/tui-repo");
    save_codebase_index_metadata(&mut conn, metadata.clone())
        .expect("codebase index metadata should save");
    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    writer
        .sender
        .send(ModelEvent::InsertCommand {
            metadata: StartedCommandMetadata {
                command: "ls".to_owned(),
                start_ts: Some(Local::now()),
                pwd: Some("/tmp/tui-repo".to_owned()),
                shell: Some("zsh".to_owned()),
                username: Some("test-user".to_owned()),
                hostname: Some("test-host".to_owned()),
                session_id: Some(SessionId::from(1)),
                git_branch: None,
                cloud_workflow_id: None,
                workflow_command: None,
                is_agent_executed: false,
            },
        })
        .expect("insert command event should send");
    writer
        .sender
        .send(ModelEvent::UpsertUserProfiles {
            profiles: vec![UserProfileWithUID {
                firebase_uid: UserUid::new("creator-uid"),
                display_name: Some("MCP Creator".to_owned()),
                email: "creator@example.com".to_owned(),
                photo_url: String::new(),
            }],
        })
        .expect("user profile event should send");
    writer
        .sender
        .send(ModelEvent::Terminate)
        .expect("terminate event should send");
    writer.handle.join().expect("writer should terminate");

    let mut conn = setup_database(&database_path).expect("database should reopen");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::TuiFrontend)
        .expect("persisted data should load");
    // The TUI data scope skips GUI session restoration...
    assert!(restored.app_state.is_none());
    // ...but restores command history and shared data like creator profiles and
    // codebase index metadata.
    assert_eq!(restored.command_history.len(), 1);
    assert_eq!(restored.command_history[0].command, "ls");
    assert_eq!(restored.user_profiles.len(), 1);
    assert_eq!(
        restored.user_profiles[0].display_name.as_deref(),
        Some("MCP Creator")
    );
    assert_eq!(restored.codebase_indices.len(), 1);
    assert_eq!(restored.codebase_indices[0].path, metadata.path);
}

#[test]
fn sqlite_writer_reuses_codebase_index_metadata_events() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let conn = setup_database(&database_path).expect("database should initialize");

    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    let metadata = test_codebase_metadata("/tmp/writer-repo");
    writer
        .sender
        .send(ModelEvent::UpsertCodebaseIndexMetadata {
            index_metadata: Box::new(metadata.clone()),
        })
        .expect("upsert event should send");
    writer
        .sender
        .send(ModelEvent::Terminate)
        .expect("terminate event should send");
    writer.handle.join().expect("writer should terminate");

    let mut conn = setup_database(&database_path).expect("database should reopen");
    let restored = get_all_codebase_index_metadata(&mut conn).expect("metadata should load");
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].path, metadata.path);

    let writer = start_writer(conn, database_path.clone()).expect("writer should restart");
    writer
        .sender
        .send(ModelEvent::DeleteCodebaseIndexMetadata {
            repo_path: metadata.path,
        })
        .expect("delete event should send");
    writer
        .sender
        .send(ModelEvent::Terminate)
        .expect("terminate event should send");
    writer.handle.join().expect("writer should terminate");

    let mut conn = setup_database(&database_path).expect("database should reopen");
    let restored = get_all_codebase_index_metadata(&mut conn).expect("metadata should load");
    assert!(restored.is_empty());
}
#[test]
fn test_deduplicate_snapshots() {
    let local_notebook = CloudNotebook::new_local(
        CloudNotebookModel {
            title: "Hello".to_string(),
            data: "World".to_string(),
            ai_document_id: None,
            conversation_id: None,
        },
        Owner::mock_current_user(),
        None,
        ClientId::new(),
    );
    let completed_block_1 = BlockCompleted {
        pane_id: vec![1, 2, 3],
        block: Arc::new(SerializedBlock::default()),
        is_local: true,
    };
    let completed_block_2 = BlockCompleted {
        pane_id: vec![4, 5, 6],
        block: Arc::new(SerializedBlock::default()),
        is_local: true,
    };
    let snapshot_1 = AppState {
        active_window_index: Some(1),
        block_lists: Default::default(),
        windows: Default::default(),
        running_mcp_servers: Default::default(),
    };
    let snapshot_2 = AppState {
        active_window_index: Some(2),
        block_lists: Default::default(),
        windows: Default::default(),
        running_mcp_servers: Default::default(),
    };
    let snapshot_3 = AppState {
        active_window_index: Some(3),
        block_lists: Default::default(),
        windows: Default::default(),
        running_mcp_servers: Default::default(),
    };

    let original_events = vec![
        ModelEvent::UpsertNotebook {
            notebook: local_notebook.clone(),
        },
        ModelEvent::Snapshot(snapshot_1.clone()),
        ModelEvent::SaveBlock(completed_block_1.clone()),
        ModelEvent::Snapshot(snapshot_2.clone()),
        ModelEvent::SaveBlock(completed_block_2.clone()),
        ModelEvent::Snapshot(snapshot_3.clone()),
        ModelEvent::UpsertNotebook {
            notebook: local_notebook.clone(),
        },
    ];

    let filtered_events = deduplicate_events(original_events.into_iter().collect());
    assert_eq!(filtered_events.len(), 5);

    assert!(matches!(
        &filtered_events[0],
        &ModelEvent::UpsertNotebook { .. }
    ));
    // The first snapshot should have been filtered out.
    assert!(matches!(&filtered_events[1], &ModelEvent::SaveBlock(_)));
    // The second snapshot should have been filtered out.
    assert!(matches!(&filtered_events[2], &ModelEvent::SaveBlock(_)));
    // The third snapshot should be preserved.
    match &filtered_events[3] {
        ModelEvent::Snapshot(snapshot) => assert_eq!(snapshot, &snapshot_3),
        other => panic!("Expected ModelEvent::Snapshot, got {other:?}"),
    }
    assert!(matches!(
        &filtered_events[4],
        &ModelEvent::UpsertNotebook { .. }
    ));
}

#[test]
fn test_deduplicate_no_snapshots() {
    let original_events = vec![ModelEvent::SaveBlock(BlockCompleted {
        pane_id: vec![1, 2, 3],
        block: Default::default(),
        is_local: true,
    })];
    let filtered_events = deduplicate_events(original_events.into_iter().collect());
    assert_eq!(filtered_events.len(), 1);
    assert!(matches!(&filtered_events[0], &ModelEvent::SaveBlock(_)));
}

fn test_terminal_window_snapshot(vertical_tabs_panel_open: bool) -> WindowSnapshot {
    WindowSnapshot {
        tabs: vec![TabSnapshot {
            workspace_tab_id: uuid::Uuid::new_v4().to_string(),
            custom_title: None,
            root: PaneNodeSnapshot::Leaf(LeafSnapshot {
                is_focused: true,
                custom_vertical_tabs_title: None,
                contents: LeafContents::Terminal(TerminalPaneSnapshot {
                    uuid: vec![u8::from(vertical_tabs_panel_open) + 1],
                    cwd: Some("/tmp".to_string()),
                    shell_launch_data: Some(ShellLaunchData::Executable {
                        executable_path: PathBuf::from("/bin/zsh"),
                        shell_type: crate::terminal::shell::ShellType::Zsh,
                    }),
                    is_active: true,
                    is_read_only: false,
                    input_config: None,
                    llm_model_override: None,
                    active_profile_id: None,
                    conversation_ids_to_restore: vec![],
                    active_conversation_id: None,
                }),
            }),
            default_directory_color: None,
            selected_color: SelectedTabColor::default(),
            left_panel: None,
            right_panel: None,
            group_id: None,
            pinned: false,
        }],
        active_tab_index: 0,
        team_uid: None,
        bounds: None,
        fullscreen_state: Default::default(),
        quake_mode: false,
        universal_search_width: None,
        warp_ai_width: None,
        voltron_width: None,
        warp_drive_index_width: None,
        left_panel_open: false,
        vertical_tabs_panel_open,
        left_panel_width: None,
        right_panel_width: None,
        agent_management_filters: None,
        tab_groups: vec![],
    }
}

#[test]
fn test_sqlite_round_trips_vertical_tabs_panel_open() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let app_state = AppState {
        windows: vec![
            test_terminal_window_snapshot(false),
            test_terminal_window_snapshot(true),
        ],
        active_window_index: Some(1),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.active_window_index, Some(1));
    assert_eq!(
        restored
            .windows
            .iter()
            .map(|window| window.vertical_tabs_panel_open)
            .collect::<Vec<_>>(),
        vec![false, true]
    );
}

#[test]
fn sqlite_full_preserves_previously_saved_app_state() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("Original".to_owned());
    save_app_state(&mut conn, &app_state).expect("initial app state should save");
    conn.batch_execute("CREATE TABLE disk_full_probe (data BLOB);")
        .expect("probe table should be created");
    conn.batch_execute("PRAGMA max_page_count = 1;")
        .expect("database size should be limited");
    let probe_error = conn
        .batch_execute("INSERT INTO disk_full_probe VALUES (zeroblob(4194304));")
        .expect_err("database should reject growth beyond its limit");
    assert!(probe_error.to_string().to_lowercase().contains("full"));

    app_state.windows[0].tabs[0].custom_title = Some("x".repeat(4 * 1024 * 1024));
    let error = save_app_state(&mut conn, &app_state).expect_err("database should be full");
    eprintln!("SQLite write failure: {error:#}");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("previous state should remain readable")
        .app_state
        .expect("previous state should remain present");
    assert_eq!(restored.windows.len(), 1);
    assert_eq!(restored.windows[0].tabs.len(), 1);
    assert_eq!(restored.windows[0].tabs[0].custom_title.as_deref(), Some("Original"));
    conn.batch_execute("PRAGMA max_page_count = 1073741823;")
        .expect("database limit should be raised");
    reconnect_writer(&mut conn, &database_path).expect("writer connection should reopen");
    app_state.windows[0].tabs[0].custom_title = Some("Recovered".to_owned());
    save_app_state(&mut conn, &app_state).expect("writes should recover when space is available");
}

#[test]
fn writer_retries_snapshot_after_database_full() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    save_app_state(&mut conn, &app_state).expect("initial app state should save");
    conn.batch_execute("PRAGMA max_page_count = 1;")
        .expect("database size should be limited");
    let title = "x".repeat(1024 * 1024);
    app_state.windows[0].tabs[0].custom_title = Some(title.clone());
    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    writer.snapshot_sender.submit(app_state).expect("snapshot should be queued");

    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let producer_stop = stop.clone();
    let producer_sender = writer.sender.clone();
    let producer = std::thread::spawn(move || {
        while !producer_stop.load(std::sync::atomic::Ordering::Relaxed) {
            let _ = producer_sender.try_send(ModelEvent::SnapshotWake);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    });

    let deadline = instant::Instant::now() + std::time::Duration::from_secs(25);
    let mut reader = super::establish_ro_connection(database_path.to_str().unwrap())
        .expect("reader should open");
    let saved = loop {
        let restored = read_sqlite_data(&mut reader, None, PersistedDataScope::Full)
            .expect("database should remain readable")
            .app_state
            .expect("app state should remain present");
        if restored.windows[0].tabs[0].custom_title.as_deref() == Some(title.as_str()) {
            break true;
        }
        if instant::Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    producer.join().expect("producer should stop");
    writer.sender.send(ModelEvent::Terminate).expect("writer should stop");
    writer.handle.join().expect("writer should terminate");
    assert!(saved, "writer did not retry the snapshot under continuous traffic");
}

#[test]
fn writer_reopens_database_with_special_characters_in_path() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let directory = tempdir.path().join("workspace #100%");
    std::fs::create_dir(&directory).expect("database directory should be created");
    let database_path = directory.join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    reconnect_writer(&mut conn, &database_path).expect("writer should reopen the database");
    read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("reopened database should be readable");
}

#[test]
fn local_workspace_operation_is_rejected_when_writer_queue_is_full() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    sender.send(ModelEvent::Terminate).expect("queue should fill");
    let (result_sender, result_receiver) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let result = crate::persistence::apply_local_workspace_operation(
            &sender,
            crate::persistence::LocalWorkspaceOperation::Select {
                organization_id: None,
                project_id: None,
            },
        );
        let _ = result_sender.send(result);
    });
    let result = result_receiver.recv_timeout(std::time::Duration::from_secs(2));
    assert!(matches!(receiver.try_recv(), Ok(ModelEvent::Terminate)));
    drop(receiver);
    worker.join().expect("submission thread should stop");
    assert!(result.expect("submission should not wait for the writer").is_err());
}

#[test]
fn snapshot_submission_keeps_latest_state_when_writer_queue_is_full() {
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    sender.send(ModelEvent::Terminate).expect("queue should fill");
    let pending = Arc::new(std::sync::Mutex::new(crate::persistence::SnapshotState {
        pending: None,
        accepting: true,
        generation: 0,
    }));
    let snapshots = crate::persistence::SnapshotSender::new(sender, pending.clone());
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("first".to_owned());
    snapshots.submit(app_state.clone()).expect("first snapshot should be retained");
    app_state.windows[0].tabs[0].custom_title = Some("latest".to_owned());
    snapshots.submit(app_state).expect("latest snapshot should replace the first");
    let saved = pending.lock().unwrap().pending.take().expect("latest snapshot should remain pending");
    assert_eq!(saved.windows[0].tabs[0].custom_title.as_deref(), Some("latest"));
    assert!(matches!(receiver.try_recv(), Ok(ModelEvent::Terminate)));
}

#[test]
fn snapshot_submission_discards_old_state_across_pause_and_resume() {
    let (sender, _receiver) = std::sync::mpsc::sync_channel(1);
    let state = Arc::new(std::sync::Mutex::new(crate::persistence::SnapshotState {
        pending: None,
        accepting: true,
        generation: 0,
    }));
    let snapshots = crate::persistence::SnapshotSender::new(sender, state.clone());
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("old account".to_owned());
    snapshots.submit(app_state.clone()).expect("old state should submit");
    snapshots.pause();
    snapshots.submit(app_state.clone()).expect("paused submissions should be ignored");
    assert!(state.lock().unwrap().pending.is_none());
    assert_eq!(snapshots.resume(), 1);
    app_state.windows[0].tabs[0].custom_title = Some("new account".to_owned());
    snapshots.submit(app_state).expect("new state should submit");
    let saved = state.lock().unwrap().pending.take().expect("new state should be pending");
    assert_eq!(saved.windows[0].tabs[0].custom_title.as_deref(), Some("new account"));
}

#[test]
fn writer_saves_submitted_snapshot_before_termination() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let conn = setup_database(&database_path).expect("database should initialize");
    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("last state".to_owned());
    writer.snapshot_sender.submit(app_state).expect("snapshot should be submitted");
    writer.sender.send(ModelEvent::Terminate).expect("writer should stop");
    writer.handle.join().expect("writer should terminate");
    let mut conn = setup_database(&database_path).expect("database should reopen");
    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("state should load")
        .app_state
        .expect("state should be present");
    assert_eq!(restored.windows[0].tabs[0].custom_title.as_deref(), Some("last state"));
}

#[test]
fn full_writer_queue_eventually_saves_latest_submitted_snapshot() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let conn = setup_database(&database_path).expect("database should initialize");
    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    writer.sender.send(ModelEvent::SnapshotTestBarrier { entered: entered_tx, release: std::sync::Mutex::new(release_rx) })
        .expect("barrier should queue");
    entered_rx.recv_timeout(std::time::Duration::from_secs(5)).expect("writer should block");
    for _ in 0..super::CHANNEL_SIZE {
        writer.sender.try_send(ModelEvent::SnapshotWake).expect("queue should fill");
    }
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("old".to_owned());
    writer.snapshot_sender.submit(app_state.clone()).expect("first snapshot should not block");
    app_state.windows[0].tabs[0].custom_title = Some("latest".to_owned());
    writer.snapshot_sender.submit(app_state).expect("latest snapshot should not block");
    release_tx.send(()).expect("writer should resume");
    let (saved_tx, saved_rx) = std::sync::mpsc::channel();
    let (finish_tx, finish_rx) = std::sync::mpsc::channel();
    writer.sender.send(ModelEvent::SnapshotTestBarrier { entered: saved_tx, release: std::sync::Mutex::new(finish_rx) })
        .expect("completion barrier should queue");
    saved_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("writer should reach completion barrier");
    let mut reader = super::establish_ro_connection(database_path.to_str().unwrap())
        .expect("reader should open");
    let restored = read_sqlite_data(&mut reader, None, PersistedDataScope::Full)
        .expect("state should load").app_state.expect("state should be present");
    assert_eq!(restored.windows[0].tabs[0].custom_title.as_deref(), Some("latest"));
    finish_tx.send(()).expect("writer should finish");
    writer.sender.send(ModelEvent::Terminate).expect("writer should stop");
    writer.handle.join().expect("writer should terminate");
}

#[test]
fn stale_snapshot_wake_does_not_write_new_account_state_before_reconstruction() {
    fn queue_barrier(sender: &std::sync::mpsc::SyncSender<ModelEvent>) -> (
        std::sync::mpsc::Receiver<()>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        sender.send(ModelEvent::SnapshotTestBarrier { entered: entered_tx, release: std::sync::Mutex::new(release_rx) })
            .expect("barrier should be queued");
        (entered_rx, release_tx)
    }

    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    let mut app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    app_state.windows[0].tabs[0].custom_title = Some("old account".to_owned());
    save_app_state(&mut conn, &app_state).expect("old state should save");
    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    let (entered, release) = queue_barrier(&writer.sender);
    entered.recv_timeout(std::time::Duration::from_secs(5)).expect("writer should reach barrier");

    writer.snapshot_sender.submit(app_state.clone()).expect("old state should queue");
    writer.snapshot_sender.pause();
    let generation = writer.snapshot_sender.resume();
    let (checked, continue_writer) = queue_barrier(&writer.sender);
    writer.sender.send(ModelEvent::ReconstructAndResume { generation })
        .expect("reconstruction should queue");
    app_state.windows[0].tabs[0].custom_title = Some("new account".to_owned());
    writer.snapshot_sender.submit(app_state).expect("new state should queue");
    let (saved, finish_writer) = queue_barrier(&writer.sender);
    release.send(()).expect("writer should resume");
    checked.recv_timeout(std::time::Duration::from_secs(5)).expect("writer should reach check");
    let mut reader = super::establish_ro_connection(database_path.to_str().unwrap())
        .expect("reader should open");
    let before = read_sqlite_data(&mut reader, None, PersistedDataScope::Full)
        .expect("old database should load").app_state.expect("old state should exist");
    assert_eq!(before.windows[0].tabs[0].custom_title.as_deref(), Some("old account"));
    continue_writer.send(()).expect("writer should continue");
    saved.recv_timeout(std::time::Duration::from_secs(5)).expect("writer should save new state");
    let after = read_sqlite_data(&mut reader, None, PersistedDataScope::Full)
        .expect("database should load").app_state.expect("new state should exist");
    assert_eq!(after.windows[0].tabs[0].custom_title.as_deref(), Some("new account"));
    finish_writer.send(()).expect("writer should finish");
    writer.sender.send(ModelEvent::Terminate).expect("writer should stop");
    writer.handle.join().expect("writer should terminate");
}

#[test]
fn local_workspace_tab_identity_survives_snapshot_replacement_and_close() {
    use diesel::prelude::*;

    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    let workspace_tab_id = "stable-workspace-tab";
    let mut window = test_terminal_window_snapshot(false);
    window.tabs[0].workspace_tab_id = workspace_tab_id.to_string();
    let app_state = AppState {
        windows: vec![window],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("initial app state should save");
    let first_session_tab_id: i32 = schema::local_workspace_tab_identities::table
        .filter(schema::local_workspace_tab_identities::workspace_tab_id.eq(workspace_tab_id))
        .select(schema::local_workspace_tab_identities::session_tab_id.assume_not_null())
        .first(&mut conn)
        .expect("workspace tab should map to a session row");
    assert_eq!(
        schema::tabs::table
            .filter(schema::tabs::id.eq(first_session_tab_id))
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        1
    );
    let identity_id: i32 = schema::local_workspace_tab_identities::table
        .filter(schema::local_workspace_tab_identities::workspace_tab_id.eq(workspace_tab_id))
        .select(schema::local_workspace_tab_identities::id)
        .first(&mut conn)
        .expect("workspace tab identity should be persisted");
    diesel::sql_query(
        "INSERT INTO local_workspace_organizations (id, name, sort_order) VALUES (1, 'Org', 0)",
    )
    .execute(&mut conn)
    .unwrap();
    diesel::sql_query(
        "INSERT INTO local_workspace_projects (id, organization_id, name, path, path_key, sort_order) VALUES (1, 1, 'Projeto', '/tmp/projeto', '/tmp/projeto', 0)",
    )
    .execute(&mut conn)
    .unwrap();
    diesel::sql_query(
        "INSERT INTO local_workspace_project_tabs (project_id, tab_id, sort_order, is_active) VALUES (1, ?, 0, 1)",
    )
    .bind::<diesel::sql_types::Integer, _>(identity_id)
    .execute(&mut conn)
    .unwrap();

    save_app_state(&mut conn, &app_state).expect("second app state snapshot should save");
    let second_session_tab_id: i32 = schema::local_workspace_tab_identities::table
        .filter(schema::local_workspace_tab_identities::workspace_tab_id.eq(workspace_tab_id))
        .select(schema::local_workspace_tab_identities::session_tab_id.assume_not_null())
        .first(&mut conn)
        .expect("workspace tab should remap to a session row");
    assert_eq!(
        schema::tabs::table
            .filter(schema::tabs::id.eq(second_session_tab_id))
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        1
    );
    assert_eq!(
        schema::local_workspace_tab_identities::table
            .filter(schema::local_workspace_tab_identities::workspace_tab_id.eq(workspace_tab_id))
            .select(schema::local_workspace_tab_identities::id)
            .first::<i32>(&mut conn)
            .unwrap(),
        identity_id
    );
    assert_eq!(
        schema::local_workspace_project_tabs::table
            .filter(schema::local_workspace_project_tabs::tab_id.eq(identity_id))
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        1
    );
    assert_eq!(
        schema::tabs::table
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        1
    );
    assert_eq!(
        schema::terminal_panes::table
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        1
    );

    save_app_state(
        &mut conn,
        &AppState {
            windows: vec![],
            active_window_index: None,
            block_lists: Default::default(),
            running_mcp_servers: Default::default(),
        },
    )
    .expect("closing the tab should save");
    assert_eq!(
        schema::local_workspace_project_tabs::table
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        0
    );
    assert_eq!(
        schema::terminal_panes::table
            .select(diesel::dsl::count_star())
            .first::<i64>(&mut conn)
            .unwrap(),
        0
    );
}

#[test]
fn test_sqlite_round_trips_window_team_uid() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");
    let team_uid = ServerId::from(123);
    let mut assigned_window = test_terminal_window_snapshot(false);
    assigned_window.team_uid = Some(team_uid);

    let app_state = AppState {
        windows: vec![assigned_window, test_terminal_window_snapshot(true)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.windows[0].team_uid, Some(team_uid));
    assert_eq!(restored.windows[1].team_uid, None);
}

#[test]
fn test_sqlite_round_trips_custom_vertical_tabs_title() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let app_state = AppState {
        windows: vec![WindowSnapshot {
            tabs: vec![TabSnapshot {
                workspace_tab_id: uuid::Uuid::new_v4().to_string(),
                custom_title: None,
                root: PaneNodeSnapshot::Leaf(LeafSnapshot {
                    is_focused: true,
                    custom_vertical_tabs_title: Some("Production API".to_string()),
                    contents: LeafContents::Terminal(TerminalPaneSnapshot {
                        uuid: vec![42],
                        cwd: Some("/tmp".to_string()),
                        shell_launch_data: Some(ShellLaunchData::Executable {
                            executable_path: PathBuf::from("/bin/zsh"),
                            shell_type: crate::terminal::shell::ShellType::Zsh,
                        }),
                        is_active: true,
                        is_read_only: false,
                        input_config: None,
                        llm_model_override: None,
                        active_profile_id: None,
                        conversation_ids_to_restore: vec![],
                        active_conversation_id: None,
                    }),
                }),
                default_directory_color: None,
                selected_color: SelectedTabColor::default(),
                left_panel: None,
                right_panel: None,
                group_id: None,
                pinned: false,
            }],
            active_tab_index: 0,
            team_uid: None,
            bounds: None,
            fullscreen_state: Default::default(),
            quake_mode: false,
            universal_search_width: None,
            warp_ai_width: None,
            voltron_width: None,
            warp_drive_index_width: None,
            left_panel_open: false,
            vertical_tabs_panel_open: false,
            left_panel_width: None,
            right_panel_width: None,
            agent_management_filters: None,
            tab_groups: vec![],
        }],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    let PaneNodeSnapshot::Leaf(LeafSnapshot {
        custom_vertical_tabs_title,
        ..
    }) = &restored.windows[0].tabs[0].root
    else {
        panic!("Expected terminal pane leaf");
    };
    assert_eq!(
        custom_vertical_tabs_title.as_deref(),
        Some("Production API")
    );
}

#[test]
fn test_sqlite_round_trips_code_pane_with_multiple_tabs() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let app_state = AppState {
        windows: vec![WindowSnapshot {
            tabs: vec![TabSnapshot {
                workspace_tab_id: uuid::Uuid::new_v4().to_string(),
                custom_title: None,
                root: PaneNodeSnapshot::Leaf(LeafSnapshot {
                    is_focused: true,
                    custom_vertical_tabs_title: None,
                    contents: LeafContents::Code(CodePaneSnapShot::Local {
                        tabs: vec![
                            CodePaneTabSnapshot {
                                path: Some(PathBuf::from("/tmp/main.rs")),
                            },
                            CodePaneTabSnapshot {
                                path: Some(PathBuf::from("/tmp/lib.rs")),
                            },
                            CodePaneTabSnapshot { path: None },
                        ],
                        active_tab_index: 1,
                        source: Some(CodeSource::FileTree {
                            location: crate::code::buffer_location::LocalOrRemotePath::Local(
                                PathBuf::from("/tmp/main.rs"),
                            ),
                        }),
                    }),
                }),
                default_directory_color: None,
                selected_color: SelectedTabColor::default(),
                left_panel: None,
                right_panel: None,
                group_id: None,
                pinned: false,
            }],
            active_tab_index: 0,
            team_uid: None,
            bounds: None,
            fullscreen_state: Default::default(),
            quake_mode: false,
            universal_search_width: None,
            warp_ai_width: None,
            voltron_width: None,
            warp_drive_index_width: None,
            left_panel_open: false,
            vertical_tabs_panel_open: false,
            left_panel_width: None,
            right_panel_width: None,
            agent_management_filters: None,
            tab_groups: vec![],
        }],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.windows.len(), 1);
    let restored_tab = &restored.windows[0].tabs[0];
    let PaneNodeSnapshot::Leaf(LeafSnapshot {
        contents:
            LeafContents::Code(CodePaneSnapShot::Local {
                tabs,
                active_tab_index,
                source,
            }),
        ..
    }) = &restored_tab.root
    else {
        panic!("Expected code pane leaf");
    };

    assert_eq!(tabs.len(), 3);
    assert_eq!(*active_tab_index, 1);
    assert_eq!(tabs[0].path, Some(PathBuf::from("/tmp/main.rs")));
    assert_eq!(tabs[1].path, Some(PathBuf::from("/tmp/lib.rs")));
    assert_eq!(tabs[2].path, None);
    assert!(matches!(source, Some(CodeSource::FileTree { .. })));
}

/// Verifies that a tab group and its membership round-trip through save/restore.
#[test]
fn test_sqlite_round_trips_tab_groups() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let group_id = TabGroupId::new();
    let tab_in_group = TabSnapshot {
        workspace_tab_id: uuid::Uuid::new_v4().to_string(),
        custom_title: None,
        root: PaneNodeSnapshot::Leaf(LeafSnapshot {
            is_focused: true,
            custom_vertical_tabs_title: None,
            contents: LeafContents::Terminal(TerminalPaneSnapshot {
                uuid: vec![1],
                cwd: Some("/tmp/grouped".to_string()),
                shell_launch_data: Some(ShellLaunchData::Executable {
                    executable_path: PathBuf::from("/bin/zsh"),
                    shell_type: crate::terminal::shell::ShellType::Zsh,
                }),
                is_active: true,
                is_read_only: false,
                input_config: None,
                llm_model_override: None,
                active_profile_id: None,
                conversation_ids_to_restore: vec![],
                active_conversation_id: None,
            }),
        }),
        default_directory_color: None,
        selected_color: SelectedTabColor::default(),
        left_panel: None,
        right_panel: None,
        group_id: Some(group_id),
        pinned: false,
    };
    let tab_outside_group = TabSnapshot {
        workspace_tab_id: uuid::Uuid::new_v4().to_string(),
        custom_title: None,
        root: PaneNodeSnapshot::Leaf(LeafSnapshot {
            is_focused: false,
            custom_vertical_tabs_title: None,
            contents: LeafContents::Terminal(TerminalPaneSnapshot {
                uuid: vec![2],
                cwd: Some("/tmp/ungrouped".to_string()),
                shell_launch_data: Some(ShellLaunchData::Executable {
                    executable_path: PathBuf::from("/bin/zsh"),
                    shell_type: crate::terminal::shell::ShellType::Zsh,
                }),
                is_active: false,
                is_read_only: false,
                input_config: None,
                llm_model_override: None,
                active_profile_id: None,
                conversation_ids_to_restore: vec![],
                active_conversation_id: None,
            }),
        }),
        default_directory_color: None,
        selected_color: SelectedTabColor::default(),
        left_panel: None,
        right_panel: None,
        group_id: None,
        pinned: false,
    };

    let app_state = AppState {
        windows: vec![WindowSnapshot {
            tabs: vec![tab_in_group, tab_outside_group],
            active_tab_index: 0,
            team_uid: None,
            bounds: None,
            fullscreen_state: Default::default(),
            quake_mode: false,
            universal_search_width: None,
            warp_ai_width: None,
            voltron_width: None,
            warp_drive_index_width: None,
            left_panel_open: false,
            vertical_tabs_panel_open: false,
            left_panel_width: None,
            right_panel_width: None,
            agent_management_filters: None,
            tab_groups: vec![TabGroupSnapshot {
                id: group_id,
                name: Some("Backend".to_string()),
                color: SelectedTabColor::Color(AnsiColorIdentifier::Blue),
                collapsed: true,
                pinned: false,
            }],
        }],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.windows.len(), 1);
    let restored_window = &restored.windows[0];
    assert_eq!(restored_window.tab_groups.len(), 1);
    let restored_group = &restored_window.tab_groups[0];
    assert_eq!(restored_group.name.as_deref(), Some("Backend"));
    assert_eq!(
        restored_group.color,
        SelectedTabColor::Color(AnsiColorIdentifier::Blue)
    );
    assert!(restored_group.collapsed);

    // The in-memory `TabGroupId` is minted fresh on restore, so we check that
    // the grouped tab points at the restored group, and the ungrouped tab
    // remains ungrouped.
    assert_eq!(restored_window.tabs.len(), 2);
    assert_eq!(restored_window.tabs[0].group_id, Some(restored_group.id));
    assert_eq!(restored_window.tabs[1].group_id, None);
}

/// Verifies that the `pinned` flag on tabs and tab groups round-trips through
/// save/restore so the user's pinned layout survives an app restart.
#[test]
fn test_sqlite_round_trips_pinned_state() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let pinned_group_id = TabGroupId::new();
    let unpinned_group_id = TabGroupId::new();

    let pinned_tab = TabSnapshot {
        workspace_tab_id: uuid::Uuid::new_v4().to_string(),
        custom_title: None,
        root: PaneNodeSnapshot::Leaf(LeafSnapshot {
            is_focused: true,
            custom_vertical_tabs_title: None,
            contents: LeafContents::Terminal(TerminalPaneSnapshot {
                uuid: vec![10],
                cwd: Some("/tmp/pinned".to_string()),
                shell_launch_data: Some(ShellLaunchData::Executable {
                    executable_path: PathBuf::from("/bin/zsh"),
                    shell_type: crate::terminal::shell::ShellType::Zsh,
                }),
                is_active: true,
                is_read_only: false,
                input_config: None,
                llm_model_override: None,
                active_profile_id: None,
                conversation_ids_to_restore: vec![],
                active_conversation_id: None,
            }),
        }),
        default_directory_color: None,
        selected_color: SelectedTabColor::default(),
        left_panel: None,
        right_panel: None,
        group_id: None,
        pinned: true,
    };
    let unpinned_tab = TabSnapshot {
        workspace_tab_id: uuid::Uuid::new_v4().to_string(),
        custom_title: None,
        root: PaneNodeSnapshot::Leaf(LeafSnapshot {
            is_focused: false,
            custom_vertical_tabs_title: None,
            contents: LeafContents::Terminal(TerminalPaneSnapshot {
                uuid: vec![11],
                cwd: Some("/tmp/unpinned".to_string()),
                shell_launch_data: Some(ShellLaunchData::Executable {
                    executable_path: PathBuf::from("/bin/zsh"),
                    shell_type: crate::terminal::shell::ShellType::Zsh,
                }),
                is_active: false,
                is_read_only: false,
                input_config: None,
                llm_model_override: None,
                active_profile_id: None,
                conversation_ids_to_restore: vec![],
                active_conversation_id: None,
            }),
        }),
        default_directory_color: None,
        selected_color: SelectedTabColor::default(),
        left_panel: None,
        right_panel: None,
        group_id: Some(unpinned_group_id),
        pinned: false,
    };
    let tab_in_pinned_group = TabSnapshot {
        workspace_tab_id: uuid::Uuid::new_v4().to_string(),
        custom_title: None,
        root: PaneNodeSnapshot::Leaf(LeafSnapshot {
            is_focused: false,
            custom_vertical_tabs_title: None,
            contents: LeafContents::Terminal(TerminalPaneSnapshot {
                uuid: vec![12],
                cwd: Some("/tmp/pinned-group".to_string()),
                shell_launch_data: Some(ShellLaunchData::Executable {
                    executable_path: PathBuf::from("/bin/zsh"),
                    shell_type: crate::terminal::shell::ShellType::Zsh,
                }),
                is_active: false,
                is_read_only: false,
                input_config: None,
                llm_model_override: None,
                active_profile_id: None,
                conversation_ids_to_restore: vec![],
                active_conversation_id: None,
            }),
        }),
        default_directory_color: None,
        selected_color: SelectedTabColor::default(),
        left_panel: None,
        right_panel: None,
        group_id: Some(pinned_group_id),
        pinned: false,
    };

    let app_state = AppState {
        windows: vec![WindowSnapshot {
            tabs: vec![pinned_tab, tab_in_pinned_group, unpinned_tab],
            active_tab_index: 0,
            team_uid: None,
            bounds: None,
            fullscreen_state: Default::default(),
            quake_mode: false,
            universal_search_width: None,
            warp_ai_width: None,
            voltron_width: None,
            warp_drive_index_width: None,
            left_panel_open: false,
            vertical_tabs_panel_open: false,
            left_panel_width: None,
            right_panel_width: None,
            agent_management_filters: None,
            tab_groups: vec![
                TabGroupSnapshot {
                    id: pinned_group_id,
                    name: Some("Pinned".to_string()),
                    color: SelectedTabColor::default(),
                    collapsed: false,
                    pinned: true,
                },
                TabGroupSnapshot {
                    id: unpinned_group_id,
                    name: Some("Loose".to_string()),
                    color: SelectedTabColor::default(),
                    collapsed: false,
                    pinned: false,
                },
            ],
        }],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.windows.len(), 1);
    let restored_window = &restored.windows[0];

    // Tabs come back in insertion order; pinned flag should match what we saved.
    assert_eq!(restored_window.tabs.len(), 3);
    assert!(restored_window.tabs[0].pinned);
    assert!(!restored_window.tabs[1].pinned);
    assert!(!restored_window.tabs[2].pinned);

    // Both groups round-trip with their pinned state preserved. Group ids are
    // minted fresh on restore, so we look them up by name.
    assert_eq!(restored_window.tab_groups.len(), 2);
    let restored_pinned_group = restored_window
        .tab_groups
        .iter()
        .find(|group| group.name.as_deref() == Some("Pinned"))
        .expect("pinned group should restore");
    let restored_loose_group = restored_window
        .tab_groups
        .iter()
        .find(|group| group.name.as_deref() == Some("Loose"))
        .expect("unpinned group should restore");
    assert!(restored_pinned_group.pinned);
    assert!(!restored_loose_group.pinned);
}

fn assert_encode_then_decode_preserves_original_path(original_path: PathBuf) {
    let bytes = encode_path(original_path.clone());
    let decoded_path = decode_path(bytes);
    assert_eq!(original_path, decoded_path);
}

/// Test that a local path can be encoded and decoded. We use this when persisting a local
/// file path for notebooks in sqlite. We need this test because Windows `OsString`s are
/// often arbitrary sequences of 16-bit values, unlike Unix which uses sequences of 8-bit
/// values (bytes). Since `diesel::sql_types::Binary` deals with sequences of bytes (`u8`)
/// we need to perform special casting on `OsString`s on Windows.
#[test]
fn test_path_encode_decode() {
    // Empty path
    assert_encode_then_decode_preserves_original_path(PathBuf::new());

    // Windows-style paths
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"C:\windows\system32.dll"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("c:temp"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"\temp"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"\temp\emoji\🙈.txt"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"\temp\ñoñàscii\temp.txt"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"\temp\hindi\हिन्दी"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from(r"\temp\cjk\狗没有耐心"));

    // Unix-style paths
    assert_encode_then_decode_preserves_original_path(PathBuf::from(
        "/home/persistence/example.sql",
    ));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("./database/log.txt"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("/temp/emoji/🙈.txt"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("/temp/ñoñàscii/temp.txt"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("/temp/hindi/हिन्दी"));
    assert_encode_then_decode_preserves_original_path(PathBuf::from("/temp/cjk/狗没有耐心"));
}

#[test]
fn test_deserialize_corrupted_guests() {
    let _ = FeatureFlag::SharedWithMe.override_enabled(true);
    // Use a hardcoded timestamp to ensure this test works on systems with more-than-microsecond
    // precision.
    let permissions_ts_micros = 123456;
    let permissions_ts =
        ServerTimestamp::from_unix_timestamp_micros(permissions_ts_micros).unwrap();

    let db_permissions = ObjectPermissions {
        id: 42,
        object_metadata_id: 10,
        subject_type: "TEAM".to_string(),
        subject_id: Some("7".to_string()),
        subject_uid: "team_uid12345678912345".to_string(),
        permissions_last_updated_at: Some(permissions_ts_micros),
        // This is not a valid set of encoded object guests.
        object_guests: Some(vec![1, 2, 3]),
        anyone_with_link_access_level: None,
        anyone_with_link_source: None,
    };

    // The overall permissions should successfully convert, minus the object guests.
    let cloud_permissions = to_cloud_object_permissions(&db_permissions, None);
    assert_eq!(
        cloud_permissions,
        Some(CloudObjectPermissions {
            owner: Owner::Team {
                team_uid: crate::server::ids::ServerId::from_string_lossy("team_uid12345678912345"),
            },
            permissions_last_updated_ts: Some(permissions_ts),
            anyone_with_link: None,
            guests: vec![],
        })
    );
}

// Regression: GH#10083. The macOS green-tile button could leave a 1px-wide
// window bound in `AppContext::window_bounds`, which previously round-tripped
// through SQLite and restored as an unusable 1px sliver. Bounds below the
// platform minimum window size must be dropped on save.
#[test]
fn test_sqlite_drops_too_small_bounds_on_save() {
    use diesel::prelude::*;

    use crate::persistence::schema::windows;

    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    let mut snapshot = test_terminal_window_snapshot(false);
    snapshot.bounds = Some(RectF::new(
        Vector2F::new(0.0, -1410.0),
        Vector2F::new(1.0, 1410.0),
    ));

    let app_state = AppState {
        windows: vec![snapshot],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };

    save_app_state(&mut conn, &app_state).expect("app state should save");

    // Query the row directly so the assertion isolates the save guard and is
    // not masked by the read-side guard in `read_sqlite_data`.
    let row: (Option<f32>, Option<f32>, Option<f32>, Option<f32>) = windows::dsl::windows
        .select((
            windows::columns::window_width,
            windows::columns::window_height,
            windows::columns::origin_x,
            windows::columns::origin_y,
        ))
        .first(&mut conn)
        .expect("a windows row should have been inserted");

    assert_eq!(
        row,
        (None, None, None, None),
        "save-path guard must persist NULL bound columns for sub-minimum geometry"
    );
}

// Regression: GH#10083. Users whose warp.sqlite already contains a 1px row
// (because they hit the bug on an earlier build) must still recover to default
// geometry on next launch rather than restoring the sliver.
#[test]
fn test_sqlite_drops_too_small_bounds_on_read() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let mut conn = setup_database(&database_path).expect("database should initialize");

    // Save with no bounds so a row exists, then corrupt it directly to bypass
    // the save-path guard and simulate a pre-existing bad row.
    let app_state = AppState {
        windows: vec![test_terminal_window_snapshot(false)],
        active_window_index: Some(0),
        block_lists: Default::default(),
        running_mcp_servers: Default::default(),
    };
    save_app_state(&mut conn, &app_state).expect("app state should save");

    conn.batch_execute(
        "UPDATE windows \
         SET window_width = 1.0, window_height = 1410.0, \
             origin_x = 0.0, origin_y = -1410.0",
    )
    .expect("corrupting update should succeed");

    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("app state should load")
        .app_state
        .expect("app state should be present for the full scope");

    assert_eq!(restored.windows.len(), 1);
    assert!(
        restored.windows[0].bounds.is_none(),
        "tiny persisted bounds must be discarded on read so users recover from a corrupt DB"
    );
}

#[test]
fn team_member_is_disabled_round_trips_through_sqlite_cache() {
    let tempdir = tempfile::tempdir().expect("tempdir should be created");
    let database_path = tempdir.path().join("warp.sqlite");
    let conn = setup_database(&database_path).expect("database should initialize");

    let team = Team::from_local_cache(
        ServerId::from_string_lossy(format!("{:0>22}", "team")),
        "Team".to_string(),
        None,
        None,
        Some(vec![
            TeamMember {
                uid: UserUid::new("active-user"),
                email: "active@example.com".to_string(),
                role: MembershipRole::User,
                is_disabled: false,
            },
            TeamMember {
                uid: UserUid::new("disabled-user"),
                email: "disabled@example.com".to_string(),
                role: MembershipRole::User,
                is_disabled: true,
            },
        ]),
        None,
    );
    let workspace = Workspace::from_local_cache(
        format!("{:0>22}", "workspace").into(),
        "Workspace".to_string(),
        Some(vec![team]),
        None,
    );

    let writer = start_writer(conn, database_path.clone()).expect("writer should start");
    writer
        .sender
        .send(ModelEvent::UpsertWorkspaces {
            workspaces: vec![workspace],
        })
        .expect("upsert workspaces event should send");
    writer
        .sender
        .send(ModelEvent::Terminate)
        .expect("terminate event should send");
    writer.handle.join().expect("writer should terminate");

    let mut conn = setup_database(&database_path).expect("database should reopen");
    let restored = read_sqlite_data(&mut conn, None, PersistedDataScope::Full)
        .expect("persisted data should load");

    let members = &restored.workspaces[0].teams[0].members;
    let active_member = members
        .iter()
        .find(|member| member.email == "active@example.com")
        .expect("active member should be present");
    let disabled_member = members
        .iter()
        .find(|member| member.email == "disabled@example.com")
        .expect("disabled member should be present");
    assert!(!active_member.is_disabled);
    assert!(disabled_member.is_disabled);
}
