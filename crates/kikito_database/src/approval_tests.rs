use super::*;
use crate::connection::tests::sample;

#[test]
fn a_connection_is_unknown_until_the_user_agrees() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sub").join("bancos.json");
    let connection = sample("localhost");
    assert_eq!(approval_in(&path, folder.path(), &connection), None);

    approve_in(&path, folder.path(), &connection, Approval { agents: true }).unwrap();
    assert_eq!(
        approval_in(&path, folder.path(), &connection),
        Some(Approval { agents: true })
    );

    approve_in(
        &path,
        folder.path(),
        &connection,
        Approval { agents: false },
    )
    .unwrap();
    assert_eq!(
        approval_in(&path, folder.path(), &connection),
        Some(Approval { agents: false })
    );

    forget_in(&path, folder.path(), &connection).unwrap();
    assert_eq!(approval_in(&path, folder.path(), &connection), None);
}

#[test]
fn another_address_or_project_asks_again() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bancos.json");
    let connection = sample("localhost");
    approve_in(&path, folder.path(), &connection, Approval { agents: true }).unwrap();

    assert_eq!(
        approval_in(&path, folder.path(), &sample("db.exemplo.com")),
        None
    );
    let mut other = connection.clone();
    other.database = "outra".to_owned();
    assert_eq!(approval_in(&path, folder.path(), &other), None);
    let neighbor = tempfile::tempdir().unwrap();
    assert_eq!(approval_in(&path, neighbor.path(), &connection), None);
}

#[test]
fn a_new_password_does_not_ask_again_and_is_never_written() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bancos.json");
    let mut connection = sample("localhost");
    approve_in(&path, folder.path(), &connection, Approval { agents: true }).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().contains("segredo-forte"));

    connection.password = crate::connection::Secret::new("outra-senha".to_owned());
    assert!(approval_in(&path, folder.path(), &connection).is_some());
}

#[test]
fn a_damaged_file_approves_nothing_and_is_not_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("bancos.json");
    fs::write(&path, "{ quebrado").unwrap();
    let connection = sample("localhost");
    assert_eq!(approval_in(&path, folder.path(), &connection), None);
    assert!(approve_in(&path, folder.path(), &connection, Approval { agents: true }).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ quebrado");
}
