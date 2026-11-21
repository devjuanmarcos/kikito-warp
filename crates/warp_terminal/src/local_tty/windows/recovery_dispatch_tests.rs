use std::io::Cursor;
use std::sync::{Arc, Mutex, mpsc};

use super::*;
use super::super::recovery_protocol::Response;
use super::super::recovery_session::RecoverySession;

#[derive(Default)]
struct Duplex {
    input: Cursor<Vec<u8>>,
    output: Vec<u8>,
}

impl Read for Duplex {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.input.read(bytes)
    }
}

impl Write for Duplex {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.output.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn authenticated_requests_are_forwarded_and_poll_returns_output() {
    let session = Arc::new(Mutex::new(RecoverySession::new([3; 32], 16)));
    session.lock().unwrap().append(b"result").unwrap();
    let mut input = Vec::new();
    Request::Attach { token: [3; 32], cursor: 0 }.write_to(&mut input).unwrap();
    Request::Input(b"command\r".to_vec()).write_to(&mut input).unwrap();
    Request::Resize { columns: 90, rows: 30 }.write_to(&mut input).unwrap();
    Request::Poll { max_bytes: 16 }.write_to(&mut input).unwrap();
    Request::Close.write_to(&mut input).unwrap();
    let mut stream = Duplex { input: Cursor::new(input), output: Vec::new() };
    let (tx, rx) = mpsc::sync_channel(3);

    assert_eq!(serve_connection(&mut stream, RecoveryConnection::new(session, 123), &tx).unwrap(), ConnectionEnd::CloseRequested);
    assert_eq!(rx.recv().unwrap(), Action::Input(b"command\r".to_vec()));
    assert_eq!(rx.recv().unwrap(), Action::Resize { columns: 90, rows: 30 });
    assert_eq!(rx.recv().unwrap(), Action::Close);
    let mut output = Cursor::new(stream.output);
    assert_eq!(Response::read_from(&mut output).unwrap(), Response::Attached { shell_pid: 123 });
    assert_eq!(Response::read_from(&mut output).unwrap(), Response::Output { offset: 0, bytes: b"result".to_vec() });
}

#[test]
fn unauthenticated_input_never_reaches_the_terminal_host() {
    let session = Arc::new(Mutex::new(RecoverySession::new([3; 32], 16)));
    let mut input = Vec::new();
    Request::Input(b"command\r".to_vec()).write_to(&mut input).unwrap();
    let mut stream = Duplex { input: Cursor::new(input), output: Vec::new() };
    let (tx, rx) = mpsc::sync_channel(1);

    let error = serve_connection(&mut stream, RecoveryConnection::new(session, 123), &tx).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(rx.try_recv().is_err());
}
