use project_browser::{BrowserModel, ProjectId, SessionOwner};

use super::*;

#[test]
fn workspace_deletion_removes_only_the_affected_browser_groups() {
    for operation in [
        Operation::DeleteProject(1),
        Operation::DeleteOrganization(1),
    ] {
        let mut connection = connection();
        let root = tempfile::tempdir().unwrap();
        let mut browser = BrowserModel::default();
        for id in [1, 2] {
            create_organization(&mut connection, id, "Organization");
            create_project(
                &mut connection,
                id,
                id,
                &root.path().join(id.to_string()).display().to_string(),
            );
            let session = browser
                .ensure_session(SessionOwner {
                    project_id: ProjectId::new(id as u64).unwrap(),
                    terminal_session_id: None,
                })
                .unwrap();
            browser.open_tab(session, "https://example.com/").unwrap();
        }
        persistence::project_browser::save(&mut connection, browser.snapshot()).unwrap();
        local_workspace::apply(&mut connection, operation).unwrap();
        let restored = persistence::project_browser::load(&mut connection)
            .unwrap()
            .snapshot();
        assert_eq!(restored.sessions.len(), 1);
        assert_eq!(
            restored.sessions[0].owner.project_id,
            ProjectId::new(2).unwrap()
        );
    }
}

#[test]
fn failed_workspace_deletion_rolls_back_browser_cleanup() {
    let mut connection = connection();
    let mut browser = BrowserModel::default();
    let session = browser
        .ensure_session(SessionOwner {
            project_id: ProjectId::new(99).unwrap(),
            terminal_session_id: None,
        })
        .unwrap();
    browser.open_tab(session, "https://example.com/").unwrap();
    let snapshot = browser.snapshot();
    persistence::project_browser::save(&mut connection, snapshot.clone()).unwrap();
    assert!(local_workspace::apply(&mut connection, Operation::DeleteProject(99)).is_err());
    assert_eq!(
        persistence::project_browser::load(&mut connection)
            .unwrap()
            .snapshot(),
        snapshot
    );
}
