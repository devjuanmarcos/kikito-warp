use super::*;

#[test]
fn available_output_tracks_the_authenticated_cursor() {
    let mut session = RecoverySession::new([7; 32], 8);
    let lease = session.attach(&[7; 32], 0).unwrap();
    assert_eq!(session.available(lease).unwrap(), 0);
    session.append(b"hello").unwrap();
    assert_eq!(session.available(lease).unwrap(), 5);
    session.read(lease, &mut [0; 2]).unwrap();
    assert_eq!(session.available(lease).unwrap(), 3);
    assert_eq!(session.available(lease + 1), Err(SessionReadError::NotAttached));
}

#[test]
fn a_disconnected_client_can_reconnect_without_restarting_the_session() {
    let mut session = RecoverySession::new([1; 32], 16);
    let first = session.attach(&[1; 32], 0).unwrap();
    session.append(b"before").unwrap();
    let mut output = [0; 16];
    let read = session.read(first, &mut output).unwrap();
    assert_eq!(&output[..read.len], b"before");
    assert!(session.detach(first));

    session.append(b"after").unwrap();
    let second = session.attach(&[1; 32], read.next).unwrap();
    let read = session.read(second, &mut output).unwrap();
    assert_eq!(&output[..read.len], b"after");
    assert_eq!(read.lost_bytes, 0);
}

#[test]
fn attach_rejects_wrong_credentials_and_a_second_live_client() {
    let mut session = RecoverySession::new([1; 32], 16);
    assert_eq!(session.attach(&[2; 32], 0), Err(AttachError::Unauthorized));
    let lease = session.attach(&[1; 32], 0).unwrap();
    assert_eq!(session.attach(&[1; 32], 0), Err(AttachError::AlreadyAttached));
    assert!(session.detach(lease));
}

#[test]
fn an_old_client_cannot_disconnect_or_read_a_new_connection() {
    let mut session = RecoverySession::new([1; 32], 16);
    let old = session.attach(&[1; 32], 0).unwrap();
    assert!(session.detach(old));
    let current = session.attach(&[1; 32], 0).unwrap();

    assert!(!session.detach(old));
    assert_eq!(session.read(old, &mut [0; 8]), Err(SessionReadError::NotAttached));
    assert!(session.read(current, &mut [0; 8]).is_ok());
}

#[test]
fn a_future_cursor_is_rejected_without_claiming_the_session() {
    let mut session = RecoverySession::new([1; 32], 16);
    assert_eq!(session.attach(&[1; 32], 1), Err(AttachError::FutureCursor));
    assert!(session.attach(&[1; 32], 0).is_ok());
}

#[test]
fn reconnect_reports_output_discarded_while_disconnected() {
    let mut session = RecoverySession::new([1; 32], 4);
    session.append(b"abcdef").unwrap();
    let lease = session.attach(&[1; 32], 0).unwrap();
    let mut output = [0; 8];
    let read = session.read(lease, &mut output).unwrap();
    assert_eq!(&output[..read.len], b"cdef");
    assert_eq!(read.lost_bytes, 2);
    assert_eq!(read.next, 6);
}
