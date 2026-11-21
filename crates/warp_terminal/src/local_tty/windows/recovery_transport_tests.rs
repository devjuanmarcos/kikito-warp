use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

static NEXT_PIPE: AtomicU64 = AtomicU64::new(0);

fn unique_name() -> String {
    format!(
        r"\\.\pipe\kikito-recovery-test-{}-{}",
        std::process::id(),
        NEXT_PIPE.fetch_add(1, Ordering::Relaxed)
    )
}

#[test]
fn restricted_pipe_transfers_bytes_in_both_directions() {
    let name = unique_name();
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    let client = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new().read(true).write(true).open(name).unwrap();
        file.write_all(b"input").unwrap();
        let mut output = [0; 6];
        file.read_exact(&mut output).unwrap();
        assert_eq!(&output, b"output");
    });

    pipe.connect().unwrap();
    let mut input = [0; 5];
    pipe.read_exact(&mut input).unwrap();
    assert_eq!(&input, b"input");
    pipe.write_all(b"output").unwrap();
    client.join().unwrap();
}

#[test]
fn duplicate_server_cannot_claim_an_existing_pipe_name() {
    let name = unique_name();
    let _first = RestrictedPipe::create(&name).unwrap();
    assert!(RestrictedPipe::create(&name).is_err());
}

#[test]
fn the_same_server_accepts_a_new_client_after_disconnect() {
    let name = unique_name();
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    let first_name = name.clone();
    let first = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new().read(true).write(true).open(first_name).unwrap();
        file.write_all(b"one").unwrap();
    });
    pipe.connect().unwrap();
    let mut input = [0; 3];
    pipe.read_exact(&mut input).unwrap();
    assert_eq!(&input, b"one");
    first.join().unwrap();
    pipe.disconnect().unwrap();

    let second = std::thread::spawn(move || {
        let mut file = std::fs::OpenOptions::new().read(true).write(true).open(name).unwrap();
        file.write_all(b"two").unwrap();
    });
    pipe.connect().unwrap();
    pipe.read_exact(&mut input).unwrap();
    assert_eq!(&input, b"two");
    second.join().unwrap();
    pipe.disconnect().unwrap();
}

#[test]
fn the_pipe_dacl_grants_access_only_to_its_owner() {
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    use windows::core::PWSTR;

    let pipe = RestrictedPipe::create(&unique_name()).unwrap();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    let mut text = PWSTR::null();
    unsafe {
        GetSecurityInfo(
            HANDLE(pipe.file.as_raw_handle()),
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
        .ok()
        .unwrap();
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            None,
        )
        .unwrap();
        let sddl = text.to_string().unwrap();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        assert_eq!(sddl, "D:P(A;;FA;;;OW)");
    }
}

#[test]
fn authenticated_client_reconnects_and_receives_output_produced_while_disconnected() {
    use std::sync::{Arc, Mutex, mpsc};

    use super::super::recovery_connection::{Action, RecoveryConnection};
    use super::super::recovery_protocol::{Request, Response};
    use super::super::recovery_session::RecoverySession;

    let name = unique_name();
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    let shared = Arc::new(Mutex::new(RecoverySession::new([9; 32], 32)));
    let (ready_tx, ready_rx) = mpsc::channel();
    let server = std::thread::spawn(move || {
        pipe.connect().unwrap();
        let mut first = RecoveryConnection::new(shared.clone(), 123);
        let request = Request::read_from(&mut pipe).unwrap();
        let Action::Reply(response) = first.handle(request).unwrap() else {
            panic!("expected attach response");
        };
        response.write_to(&mut pipe).unwrap();
        shared.lock().unwrap().append(b"before").unwrap();
        let mut bytes = [0; 32];
        let read = first.read_output(&mut bytes).unwrap();
        Response::Output { offset: read.next - read.len as u64, bytes: bytes[..read.len].to_vec() }
            .write_to(&mut pipe)
            .unwrap();
        assert!(Request::read_from(&mut pipe).is_err());
        drop(first);
        pipe.disconnect().unwrap();
        shared.lock().unwrap().append(b"after").unwrap();
        ready_tx.send(()).unwrap();

        pipe.connect().unwrap();
        let mut second = RecoveryConnection::new(shared, 123);
        let request = Request::read_from(&mut pipe).unwrap();
        let Action::Reply(response) = second.handle(request).unwrap() else {
            panic!("expected attach response");
        };
        response.write_to(&mut pipe).unwrap();
        let read = second.read_output(&mut bytes).unwrap();
        Response::Output { offset: read.next - read.len as u64, bytes: bytes[..read.len].to_vec() }
            .write_to(&mut pipe)
            .unwrap();
    });

    let mut first = std::fs::OpenOptions::new().read(true).write(true).open(&name).unwrap();
    Request::Attach { token: [9; 32], cursor: 0 }.write_to(&mut first).unwrap();
    assert_eq!(Response::read_from(&mut first).unwrap(), Response::Attached { shell_pid: 123 });
    assert_eq!(Response::read_from(&mut first).unwrap(), Response::Output { offset: 0, bytes: b"before".to_vec() });
    drop(first);
    ready_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();

    let mut second = std::fs::OpenOptions::new().read(true).write(true).open(name).unwrap();
    Request::Attach { token: [9; 32], cursor: 6 }.write_to(&mut second).unwrap();
    assert_eq!(Response::read_from(&mut second).unwrap(), Response::Attached { shell_pid: 123 });
    assert_eq!(Response::read_from(&mut second).unwrap(), Response::Output { offset: 6, bytes: b"after".to_vec() });
    server.join().unwrap();
}

#[test]
fn client_waits_for_a_host_that_has_not_created_its_pipe_yet() {
    use super::super::recovery_client::RecoveryClient;
    use super::super::recovery_protocol::{Request, Response};

    let name = unique_name();
    let client_name = name.clone();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let client = std::thread::spawn(move || {
        started_tx.send(()).unwrap();
        RecoveryClient::connect(std::ffi::OsStr::new(&client_name), &[9; 32], 0, 5_000).unwrap().pid()
    });
    started_rx.recv().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(100));
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    pipe.connect().unwrap();
    assert!(matches!(Request::read_from(&mut pipe).unwrap(), Request::Attach { .. }));
    Response::Attached { shell_pid: 123 }.write_to(&mut pipe).unwrap();
    assert_eq!(client.join().unwrap(), 123);
}
