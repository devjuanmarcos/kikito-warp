use diesel::connection::SimpleConnection;
use project_browser::{ProjectId, SessionOwner};

use super::*;

fn connection() -> SqliteConnection {
    let mut connection = SqliteConnection::establish(":memory:").unwrap();
    connection
        .batch_execute(include_str!(
            "../migrations/2026-11-30-000000_create_project_browser/up.sql"
        ))
        .unwrap();
    connection
}

fn model() -> BrowserModel {
    let mut model = BrowserModel::default();
    let session = model
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(42).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    model
        .open_tab(session, "https://example.com/first")
        .unwrap();
    model
        .open_tab(session, "https://example.com/second")
        .unwrap();
    model
}

#[test]
fn empty_database_starts_without_groups() {
    assert!(
        load(&mut connection())
            .unwrap()
            .snapshot()
            .sessions
            .is_empty()
    );
}

#[test]
fn saved_metadata_restores_order_selection_and_revokes_leases() {
    let mut connection = connection();
    let mut model = model();
    let snapshot = model.snapshot();
    let session = &snapshot.sessions[0];
    let lease = model.acquire(session.id, session.tabs[0].id).unwrap();
    save(&mut connection, model.snapshot()).unwrap();
    let restored = load(&mut connection).unwrap();
    assert_eq!(restored.snapshot(), snapshot);
    assert_eq!(restored.authorize(lease), Err(BrowserError::StaleLease));
}

#[test]
fn invalid_replacement_preserves_previous_snapshot() {
    let mut connection = connection();
    let snapshot = model().snapshot();
    save(&mut connection, snapshot.clone()).unwrap();
    let mut invalid = snapshot.clone();
    invalid.version = u32::MAX;
    assert!(matches!(
        save(&mut connection, invalid),
        Err(StorageError::Snapshot(_))
    ));
    assert_eq!(load(&mut connection).unwrap().snapshot(), snapshot);
}

#[test]
fn caller_transaction_can_roll_back_snapshot_replacement() {
    let mut connection = connection();
    let snapshot = model().snapshot();
    save(&mut connection, snapshot.clone()).unwrap();
    let result = connection.transaction::<(), StorageError, _>(|connection| {
        save(connection, BrowserModel::default().snapshot())?;
        Err(StorageError::Database(
            diesel::result::Error::RollbackTransaction,
        ))
    });
    assert!(result.is_err());
    assert_eq!(load(&mut connection).unwrap().snapshot(), snapshot);
}

#[test]
fn corrupt_database_is_reported_without_silently_resetting_tabs() {
    let mut connection = connection();
    connection
        .batch_execute("INSERT INTO project_browser_state (id, snapshot) VALUES (1, '{broken')")
        .unwrap();
    assert!(matches!(
        load(&mut connection),
        Err(StorageError::Encoding(_))
    ));
}

#[test]
fn rollback_migration_preserves_other_tables() {
    let mut connection = connection();
    connection
        .batch_execute("CREATE TABLE sentinel (value INTEGER); INSERT INTO sentinel VALUES (7);")
        .unwrap();
    connection
        .batch_execute(include_str!(
            "../migrations/2026-11-30-000000_create_project_browser/down.sql"
        ))
        .unwrap();
    let sentinel = diesel::sql_query("SELECT CAST(value AS TEXT) AS snapshot FROM sentinel")
        .get_result::<SnapshotRow>(&mut connection)
        .unwrap();
    assert_eq!(sentinel.snapshot, "7");
    assert!(load(&mut connection).is_err());
}

#[test]
fn file_database_preserves_snapshot_after_connection_restart() {
    let directory = std::env::temp_dir().join(format!(
        "kikito-browser-storage-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("metadata.sqlite");
    let snapshot = model().snapshot();
    {
        let mut connection = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        connection
            .batch_execute(include_str!(
                "../migrations/2026-11-30-000000_create_project_browser/up.sql"
            ))
            .unwrap();
        save(&mut connection, snapshot.clone()).unwrap();
    }
    {
        let mut connection = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        assert_eq!(load(&mut connection).unwrap().snapshot(), snapshot);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}

#[test]
fn project_removal_preserves_other_groups_and_cannot_be_resurrected_by_stale_snapshot() {
    let mut connection = connection();
    let mut model = model();
    let other = ProjectId::new(43).unwrap();
    let session = model
        .ensure_session(SessionOwner {
            project_id: other,
            terminal_session_id: None,
        })
        .unwrap();
    let tab = model
        .open_tab(session, "https://example.com/other")
        .unwrap();
    let stale = model.snapshot();
    save(&mut connection, stale.clone()).unwrap();
    let removed = remove_projects(&mut connection, [ProjectId::new(42).unwrap()]).unwrap();
    assert_eq!(removed.len(), 2);
    let current = load(&mut connection).unwrap().snapshot();
    assert_eq!(current.sessions.len(), 1);
    assert_eq!(current.sessions[0].tabs[0].id, tab);
    assert!(matches!(
        save_for_projects(&mut connection, stale, [other]),
        Err(StorageError::MissingProject)
    ));
    assert_eq!(load(&mut connection).unwrap().snapshot(), current);
    save_for_projects(&mut connection, current.clone(), [other]).unwrap();
    assert_eq!(load(&mut connection).unwrap().snapshot(), current);
}

#[test]
fn rolled_back_project_removal_restores_browser_groups() {
    let mut connection = connection();
    let snapshot = model().snapshot();
    save(&mut connection, snapshot.clone()).unwrap();
    let result = connection.transaction::<(), StorageError, _>(|connection| {
        remove_projects(connection, [ProjectId::new(42).unwrap()])?;
        assert!(load(connection)?.snapshot().sessions.is_empty());
        Err(StorageError::Database(
            diesel::result::Error::RollbackTransaction,
        ))
    });
    assert!(result.is_err());
    assert_eq!(load(&mut connection).unwrap().snapshot(), snapshot);
}
