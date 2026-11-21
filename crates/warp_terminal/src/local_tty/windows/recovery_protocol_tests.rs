use std::io::{Cursor, ErrorKind};

use super::*;

#[test]
fn request_round_trip_preserves_session_credentials_and_cursor() {
    let request = Request::Attach {
        token: [42; 32],
        cursor: 12345,
    };
    let mut wire = Vec::new();
    request.write_to(&mut wire).unwrap();
    assert_eq!(Request::read_from(&mut Cursor::new(wire)).unwrap(), request);
}

#[test]
fn request_round_trip_preserves_binary_terminal_input() {
    let request = Request::Input(vec![0, 27, 91, 255]);
    let mut wire = Vec::new();
    request.write_to(&mut wire).unwrap();
    assert_eq!(Request::read_from(&mut Cursor::new(wire)).unwrap(), request);
}

#[test]
fn request_rejects_input_larger_than_the_protocol_limit() {
    let mut wire = vec![2];
    wire.extend_from_slice(&u32::MAX.to_le_bytes());
    let error = Request::read_from(&mut Cursor::new(wire)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
}

#[test]
fn request_rejects_truncated_and_unknown_messages() {
    assert_eq!(
        Request::read_from(&mut Cursor::new([3, 80])).unwrap_err().kind(),
        ErrorKind::UnexpectedEof
    );
    assert_eq!(
        Request::read_from(&mut Cursor::new([255])).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
}

#[test]
fn responses_round_trip_output_and_lost_bytes() {
    let responses = [
        Response::Attached { shell_pid: 1729 },
        Response::Output { offset: 42, bytes: vec![0, 255, 27] },
        Response::Gap { from: 10, to: 42 },
        Response::Exited { exit_code: Some(7) },
        Response::Exited { exit_code: None },
        Response::ReplayBoundary { end: u64::MAX },
    ];
    let mut wire = Vec::new();
    for response in &responses {
        response.write_to(&mut wire).unwrap();
    }
    let mut reader = Cursor::new(wire);
    for expected in responses {
        assert_eq!(Response::read_from(&mut reader).unwrap(), expected);
    }
}

#[test]
fn diagnostics_do_not_include_credentials_or_terminal_content() {
    let request = Request::Attach { token: [42; 32], cursor: 0 };
    let response = Response::Output { offset: 0, bytes: b"private-terminal-output".to_vec() };
    assert!(!format!("{request:?}").contains("42, 42"));
    assert!(!format!("{response:?}").contains("112, 114"));
    assert!(!format!("{response:?}").contains("private-terminal-output"));
}

#[test]
fn request_round_trip_preserves_resize_and_close() {
    let requests = [Request::Resize { columns: 132, rows: 43 }, Request::Poll { max_bytes: 4096 }, Request::Close, Request::ReplayBoundary];
    let mut wire = Vec::new();
    for request in &requests {
        request.write_to(&mut wire).unwrap();
    }
    let mut reader = Cursor::new(wire);
    for expected in requests {
        assert_eq!(Request::read_from(&mut reader).unwrap(), expected);
    }
}

#[test]
fn invalid_poll_size_is_rejected_before_writing_a_frame() {
    let mut wire = Vec::new();
    let error = Request::Poll { max_bytes: 0 }.write_to(&mut wire).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    assert!(wire.is_empty());
}
