use std::io::{self, Cursor, Read, Write};

use super::*;
use super::super::recovery_protocol::Response;

struct Duplex {
    received: Cursor<Vec<u8>>,
    sent: Vec<u8>,
}

impl Read for Duplex {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.received.read(buf)
    }
}

impl Write for Duplex {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sent.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn stream(responses: &[Response]) -> Duplex {
    let mut received = Vec::new();
    for response in responses {
        response.write_to(&mut received).unwrap();
    }
    Duplex { received: Cursor::new(received), sent: Vec::new() }
}

#[test]
fn output_is_not_acknowledged_until_the_consumer_confirms_it() {
    let responses = [
        Response::Attached { shell_pid: 123 },
        Response::Output { offset: 4, bytes: b"abc".to_vec() },
        Response::Output { offset: 7, bytes: b"de".to_vec() },
    ];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.pid(), 123);
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Output { offset: 4, bytes: b"abc".to_vec() });
    assert_eq!(client.cursor(), 4);
    assert_eq!(client.poll(8).unwrap_err().kind(), io::ErrorKind::WouldBlock);
    client.acknowledge(7).unwrap();
    assert_eq!(client.cursor(), 7);
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Output { offset: 7, bytes: b"de".to_vec() });
}

#[test]
fn gaps_require_explicit_acknowledgement() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::Gap { from: 4, to: 9 }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Gap { from: 4, to: 9 });
    assert_eq!(client.cursor(), 4);
    assert!(client.acknowledge(8).is_err());
    client.acknowledge(9).unwrap();
    assert_eq!(client.cursor(), 9);
}

#[test]
fn unexpected_offsets_are_rejected_without_advancing_the_cursor() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::Output { offset: 5, bytes: b"bad".to_vec() }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.poll(8).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(client.cursor(), 4);
    assert_eq!(client.poll(8).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
}

#[test]
fn empty_output_does_not_require_acknowledgement() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::Output { offset: 4, bytes: vec![] }, Response::Exited { exit_code: None }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Output { offset: 4, bytes: vec![] });
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Exited { exit_code: None });
}

#[test]
fn locally_invalid_requests_do_not_break_the_connection() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::Exited { exit_code: None }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 0).unwrap();
    assert_eq!(client.resize(0, 24).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(client.send_input(vec![0; MAX_PAYLOAD + 1]).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(client.poll(8).unwrap(), ClientEvent::Exited { exit_code: None });
}

#[test]
fn connection_rejects_embedded_nul_in_pipe_name() {
    let result = RecoveryClient::connect(OsStr::new("invalid\0pipe"), &[9; 32], 0, 1);
    assert_eq!(result.err().unwrap().kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn replay_boundary_is_checked_against_the_acknowledged_cursor() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::ReplayBoundary { end: 12 }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.replay_boundary().unwrap(), 12);
    assert_eq!(client.cursor(), 4);

    let responses = [Response::Attached { shell_pid: 123 }, Response::ReplayBoundary { end: 3 }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    assert_eq!(client.replay_boundary().unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(client.cursor(), 4);
    assert_eq!(client.poll(8).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
}

#[test]
fn replay_boundary_cannot_consume_a_pending_output_response() {
    let responses = [Response::Attached { shell_pid: 123 }, Response::Output { offset: 4, bytes: b"abc".to_vec() }, Response::ReplayBoundary { end: 7 }];
    let mut client = RecoveryClient::attach(stream(&responses), &[9; 32], 4).unwrap();
    client.poll(8).unwrap();
    assert_eq!(client.replay_boundary().unwrap_err().kind(), io::ErrorKind::WouldBlock);
    client.acknowledge(7).unwrap();
    assert_eq!(client.replay_boundary().unwrap(), 7);
}
