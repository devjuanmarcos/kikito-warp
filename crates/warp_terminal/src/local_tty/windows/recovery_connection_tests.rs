use std::sync::{Arc, Mutex};

use super::*;

fn shared_session() -> Arc<Mutex<RecoverySession>> {
    Arc::new(Mutex::new(RecoverySession::new([7; 32], 4)))
}

#[test]
fn commands_are_rejected_until_the_client_authenticates() {
    let shared = shared_session();
    let mut connection = RecoveryConnection::new(shared, 123);
    assert_eq!(connection.handle(Request::Input(b"hello".to_vec())), Err(ConnectionError::NotAttached));
    assert_eq!(connection.handle(Request::Close), Err(ConnectionError::NotAttached));
    assert_eq!(connection.handle(Request::ReplayBoundary), Err(ConnectionError::NotAttached));
    assert_eq!(connection.handle(Request::Resize { columns: 80, rows: 24 }), Err(ConnectionError::NotAttached));
}

#[test]
fn replay_boundary_is_fixed_at_attach_and_requires_an_active_lease() {
    let shared = shared_session();
    shared.lock().unwrap().append(b"before").unwrap();
    let mut first = RecoveryConnection::new(shared.clone(), 123);
    first.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();
    shared.lock().unwrap().append(b"after").unwrap();
    assert_eq!(first.handle(Request::ReplayBoundary), Ok(Action::Reply(Response::ReplayBoundary { end: 6 })));
    let lease = first.lease.unwrap();
    assert!(shared.lock().unwrap().detach(lease));
    assert_eq!(first.handle(Request::ReplayBoundary), Err(ConnectionError::NotAttached));
    let mut second = RecoveryConnection::new(shared, 123);
    second.handle(Request::Attach { token: [7; 32], cursor: 6 }).unwrap();
    assert_eq!(second.handle(Request::ReplayBoundary), Ok(Action::Reply(Response::ReplayBoundary { end: 11 })));
}

#[test]
fn only_one_client_controls_the_session_and_disconnect_releases_it() {
    let shared = shared_session();
    let mut first = RecoveryConnection::new(shared.clone(), 123);
    let mut second = RecoveryConnection::new(shared, 123);
    assert_eq!(first.handle(Request::Attach { token: [7; 32], cursor: 0 }), Ok(Action::Reply(Response::Attached { shell_pid: 123 })));
    assert_eq!(second.handle(Request::Attach { token: [7; 32], cursor: 0 }), Err(ConnectionError::Attach(AttachError::AlreadyAttached)));
    drop(first);
    assert_eq!(second.handle(Request::Attach { token: [7; 32], cursor: 0 }), Ok(Action::Reply(Response::Attached { shell_pid: 123 })));
    assert_eq!(second.handle(Request::Input(b"hello".to_vec())), Ok(Action::Input(b"hello".to_vec())));
}

#[test]
fn an_invalid_secret_never_claims_the_session() {
    let shared = shared_session();
    let mut wrong = RecoveryConnection::new(shared.clone(), 123);
    let mut correct = RecoveryConnection::new(shared, 123);
    assert_eq!(wrong.handle(Request::Attach { token: [8; 32], cursor: 0 }), Err(ConnectionError::Attach(AttachError::Unauthorized)));
    assert_eq!(wrong.handle(Request::Close), Err(ConnectionError::NotAttached));
    assert!(correct.handle(Request::Attach { token: [7; 32], cursor: 0 }).is_ok());
}

#[test]
fn output_includes_the_exact_gap_and_stream_offset() {
    let shared = shared_session();
    shared.lock().unwrap().append(b"abcdef").unwrap();
    let mut connection = RecoveryConnection::new(shared, 123);
    connection.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();
    let mut output = [0; 4];
    let read = connection.read_output(&mut output).unwrap();
    assert_eq!(&output[..read.len], b"cdef");
    assert_eq!(read.lost_bytes, 2);
    assert_eq!(read.next, 6);
}

#[test]
fn invalid_conpty_dimensions_are_rejected() {
    let shared = shared_session();
    let mut connection = RecoveryConnection::new(shared, 123);
    connection.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();
    assert_eq!(connection.handle(Request::Resize { columns: 0, rows: 24 }), Err(ConnectionError::InvalidSize));
    assert_eq!(connection.handle(Request::Resize { columns: 80, rows: 32768 }), Err(ConnectionError::InvalidSize));
    assert_eq!(connection.handle(Request::Resize { columns: 80, rows: 24 }), Ok(Action::Resize { columns: 80, rows: 24 }));
}

#[test]
fn revoked_client_cannot_send_commands_or_close_the_session() {
    let shared = shared_session();
    let mut old = RecoveryConnection::new(shared.clone(), 123);
    old.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();
    let old_lease = old.lease.unwrap();
    assert!(shared.lock().unwrap().detach(old_lease));
    let mut current = RecoveryConnection::new(shared, 123);
    current.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();

    assert_eq!(old.handle(Request::Input(b"wrong".to_vec())), Err(ConnectionError::NotAttached));
    assert_eq!(old.handle(Request::Close), Err(ConnectionError::NotAttached));
    drop(old);
    assert_eq!(current.handle(Request::Close), Ok(Action::Close));
}

#[test]
fn polling_reports_a_gap_before_delivering_the_remaining_output() {
    let shared = shared_session();
    shared.lock().unwrap().append(b"abcdef").unwrap();
    let mut connection = RecoveryConnection::new(shared, 123);
    connection.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();

    assert_eq!(connection.handle(Request::Poll { max_bytes: 4 }), Ok(Action::Reply(Response::Gap { from: 0, to: 2 })));
    assert_eq!(connection.handle(Request::Poll { max_bytes: 4 }), Ok(Action::Reply(Response::Output { offset: 2, bytes: b"cdef".to_vec() })));
    assert_eq!(connection.handle(Request::Poll { max_bytes: 4 }), Ok(Action::Reply(Response::Output { offset: 6, bytes: vec![] })));
}

#[test]
fn polling_drains_output_before_reporting_the_shell_exit() {
    let shared = shared_session();
    shared.lock().unwrap().append(b"done").unwrap();
    shared.lock().unwrap().finish(Some(17));
    let mut connection = RecoveryConnection::new(shared, 123);
    connection.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();

    assert_eq!(connection.handle(Request::Poll { max_bytes: 4 }), Ok(Action::Reply(Response::Output { offset: 0, bytes: b"done".to_vec() })));
    assert_eq!(connection.handle(Request::Poll { max_bytes: 4 }), Ok(Action::Reply(Response::Exited { exit_code: Some(17) })));
}

#[test]
fn reconnect_delivers_bootstrap_before_reporting_a_gap() {
    let shared = Arc::new(Mutex::new(RecoverySession::with_prefix([7; 32], 4, 3)));
    shared.lock().unwrap().append(b"abcdefghij").unwrap();
    let mut connection = RecoveryConnection::new(shared, 123);
    connection.handle(Request::Attach { token: [7; 32], cursor: 0 }).unwrap();
    assert_eq!(connection.handle(Request::Poll { max_bytes: 8 }), Ok(Action::Reply(Response::Output { offset: 0, bytes: b"abc".to_vec() })));
    assert_eq!(connection.handle(Request::Poll { max_bytes: 8 }), Ok(Action::Reply(Response::Gap { from: 3, to: 6 })));
    assert_eq!(connection.handle(Request::Poll { max_bytes: 8 }), Ok(Action::Reply(Response::Output { offset: 6, bytes: b"ghij".to_vec() })));
}
