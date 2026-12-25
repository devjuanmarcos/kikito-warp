use std::path::PathBuf;

use super::project_startup_directory;
use crate::local_workspace::model::ProjectPathStatus;

#[test]
fn project_startup_directory_is_used_unless_known_to_be_unavailable() {
    let path = r"C:\projeto";
    for status in [ProjectPathStatus::Available, ProjectPathStatus::Checking] {
        assert_eq!(
            project_startup_directory(path, status),
            Some(PathBuf::from(path))
        );
    }
    for status in [
        ProjectPathStatus::Missing,
        ProjectPathStatus::NotDirectory,
        ProjectPathStatus::Inaccessible,
    ] {
        assert_eq!(project_startup_directory(path, status), None);
    }
}
