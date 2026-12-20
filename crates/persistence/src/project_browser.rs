//! Atomic metadata storage for the single browser coordinator that owns the global profile.

use std::collections::HashSet;

use diesel::prelude::*;
use diesel::sql_types::Text;
use diesel::sqlite::SqliteConnection;
use project_browser::{BrowserError, BrowserModel, BrowserSnapshot, BrowserTabId, ProjectId};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("browser metadata database operation failed")]
    Database(#[from] diesel::result::Error),
    #[error("browser metadata encoding is invalid")]
    Encoding(#[from] serde_json::Error),
    #[error("browser metadata snapshot is invalid")]
    Snapshot(#[from] BrowserError),
    #[error("browser snapshot references a removed workspace project")]
    MissingProject,
}

#[derive(QueryableByName)]
struct SnapshotRow {
    #[diesel(sql_type = Text)]
    snapshot: String,
}

/// Loads durable metadata without restoring runtime access grants or leases.
pub fn load(connection: &mut SqliteConnection) -> Result<BrowserModel, StorageError> {
    let row = diesel::sql_query("SELECT snapshot FROM project_browser_state WHERE id = 1")
        .get_result::<SnapshotRow>(connection)
        .optional()?;
    match row {
        Some(row) => Ok(BrowserModel::restore(serde_json::from_str(&row.snapshot)?)?),
        None => Ok(BrowserModel::default()),
    }
}

/// Replaces the coordinator's complete snapshot within the caller's database transaction.
pub fn save(
    connection: &mut SqliteConnection,
    snapshot: BrowserSnapshot,
) -> Result<(), StorageError> {
    let model = BrowserModel::restore(snapshot)?;
    let encoded = serde_json::to_string(&model.snapshot())?;
    diesel::sql_query(
        "INSERT INTO project_browser_state (id, snapshot) VALUES (1, ?) \
         ON CONFLICT(id) DO UPDATE SET snapshot = excluded.snapshot",
    )
    .bind::<Text, _>(encoded)
    .execute(connection)?;
    Ok(())
}

/// The project list must be read in the same transaction as this write.
pub fn save_for_projects(
    connection: &mut SqliteConnection,
    snapshot: BrowserSnapshot,
    projects: impl IntoIterator<Item = ProjectId>,
) -> Result<(), StorageError> {
    let projects: HashSet<_> = projects.into_iter().collect();
    if snapshot
        .sessions
        .iter()
        .any(|session| !projects.contains(&session.owner.project_id))
    {
        return Err(StorageError::MissingProject);
    }
    save(connection, snapshot)
}

/// Removes project metadata in the caller's workspace transaction, preserving the engine profile.
pub fn remove_projects(
    connection: &mut SqliteConnection,
    projects: impl IntoIterator<Item = ProjectId>,
) -> Result<Vec<BrowserTabId>, StorageError> {
    let mut model = load(connection)?;
    let removed = projects
        .into_iter()
        .flat_map(|project| model.remove_project(project))
        .collect();
    save(connection, model.snapshot())?;
    Ok(removed)
}

#[cfg(test)]
#[path = "project_browser_tests.rs"]
mod tests;
