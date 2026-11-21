use std::ffi::OsStr;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::core::PCWSTR;

use super::*;
use super::super::recovery_client::{ClientEvent, RecoveryClient};
use super::super::recovery_launch::RecoveryEndpoint;
use super::super::recovery_pty::RecoveryPty;
use super::super::recovery_bridge::RecoveryBridge;
use super::super::{Pty, PtyInner};
use crate::local_tty::{EventedPty, EventedReadWrite};
use super::super::recovery_protocol::{Request, Response};
use crate::local_tty::shell::{DirectShellStarter, ShellStarter};
use crate::shell::ShellType;

const CLIENT_NAME_ENV: &str = "KIKITO_RECOVERY_TEST_PIPE";
static NEXT_PIPE: AtomicU64 = AtomicU64::new(0);

fn options() -> PtyOptions {
    PtyOptions {
        size: crate::SizeInfo::new_without_font_metrics(24, 80),
        window_id: None,
        shell_starter: ShellStarter::Direct(DirectShellStarter::new_for_test(
            ShellType::PowerShell,
            PathBuf::from(std::env::var_os("COMSPEC").unwrap()),
            vec!["/Q".into(), "/K".into()],
        )),
        start_dir: None,
        env_vars: Default::default(),
        enable_ssh_wrapper: false,
        reuse_ssh_control_master: false,
        shell_debug_mode: false,
        honor_ps1: false,
        node_version_chip_enabled: false,
        close_fds: true,
    }
}

fn connect(name: &str) -> std::fs::File {
    let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
    assert!(unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 15_000) }.as_bool());
    OpenOptions::new().read(true).write(true).open(name).unwrap()
}

fn attach(stream: &mut (impl Read + Write), cursor: u64) -> u32 {
    Request::Attach { token: [9; 32], cursor }.write_to(stream).unwrap();
    let Response::Attached { shell_pid } = Response::read_from(stream).unwrap() else {
        panic!("expected attach response");
    };
    shell_pid
}

fn wait_for_client_marker(client: &mut RecoveryClient<std::fs::File>, marker: &str) {
    let deadline = instant::Instant::now() + Duration::from_secs(15);
    let mut collected = Vec::new();
    loop {
        match client.poll(4096).unwrap() {
            ClientEvent::Output { offset, bytes } => {
                collected.extend_from_slice(&bytes);
                if !bytes.is_empty() {
                    client.acknowledge(offset + bytes.len() as u64).unwrap();
                }
            }
            ClientEvent::Gap { .. } => panic!("terminal output was lost"),
            ClientEvent::Exited { .. } => panic!("terminal exited before producing output"),
        }
        let output = String::from_utf8_lossy(&collected);
        if output.split(marker).skip(1).any(|tail| tail.starts_with(|c: char| c.is_ascii_digit())) {
            return;
        }
        assert!(instant::Instant::now() < deadline, "timed out waiting for terminal output");
        std::thread::yield_now();
    }
}

#[test]
fn competing_host_cannot_remove_the_active_endpoint() {
    let options = options();
    let endpoint = RecoveryEndpoint::prepare(options.shell_starter.clone()).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    endpoint.save(&store, "abcd").unwrap();
    let _active_pipe = RestrictedPipe::create(&endpoint.pipe_name).unwrap();
    let init = HostInit { token: endpoint.token, options, store_key: Some("abcd".to_owned()) };
    assert!(serve_with_cleanup(&endpoint.pipe_name, init, Some(&store), |_| unreachable!(), |_, _, _| unreachable!()).is_err());
    let restored = RecoveryEndpoint::load(&store, "abcd").unwrap();
    assert!(endpoint.matches(&restored));
}

#[test]
fn shell_survives_failed_startup_acknowledgement() {
    let name = format!(r"\\.\pipe\kikito-recovery-ack-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let server_name = name.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = serve_with(&server_name, [9; 32], options(), |pid| {
            ready_tx.send(pid).unwrap();
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }, RecoveryHost::spawn_for_test);
        let _ = done_tx.send(result);
    });
    let original_pid = ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let mut client = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    assert_eq!(client.pid(), original_pid);
    client.send_input(b"echo KIKITO_ACK_RECOVERY_%RANDOM%\r".to_vec()).unwrap();
    wait_for_client_marker(&mut client, "KIKITO_ACK_RECOVERY_");
    client.close().unwrap();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
}

#[test]
fn replay_boundary_stays_fixed_while_real_conpty_produces_more_output() {
    let name = format!(r"\\.\pipe\kikito-recovery-boundary-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let server_name = name.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = serve_with(&server_name, [9; 32], options(), |pid| {
            ready_tx.send(pid).map_err(io::Error::other)
        }, RecoveryHost::spawn_for_test);
        let _ = done_tx.send(result);
    });
    let original_pid = ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let mut first = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    first.send_input(b"echo KIKITO_BOUNDARY_BEFORE_%RANDOM%\r".to_vec()).unwrap();
    wait_for_client_marker(&mut first, "KIKITO_BOUNDARY_BEFORE_");
    let first_cursor = first.cursor();
    drop(first);
    let mut second = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    assert_eq!(second.pid(), original_pid);
    let boundary = second.replay_boundary().unwrap();
    assert!(boundary >= first_cursor);
    second.send_input(b"echo KIKITO_BOUNDARY_AFTER_%RANDOM%\r".to_vec()).unwrap();
    wait_for_client_marker(&mut second, "KIKITO_BOUNDARY_AFTER_");
    assert!(second.cursor() > boundary);
    assert_eq!(second.replay_boundary().unwrap_err().kind(), io::ErrorKind::InvalidData);
    drop(second);
    let mut third = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    assert!(third.replay_boundary().unwrap() > boundary);
    third.close().unwrap();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
}

#[test]
fn real_conpty_survives_an_abrupt_client_process_exit() {
    if let Some(name) = std::env::var_os(CLIENT_NAME_ENV) {
        let mut client = connect(&name.to_string_lossy());
        assert_ne!(attach(&mut client, 0), 0);
        Request::Input(b"echo KIKITO_RECONNECT_FIRST_%RANDOM%\r".to_vec())
            .write_to(&mut client)
            .unwrap();
        std::process::exit(29);
    }

    let name = format!(r"\\.\pipe\kikito-recovery-server-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let server_name = name.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = serve_with(
            &server_name,
            [9; 32],
            options(),
            |pid| ready_tx.send(pid).map_err(io::Error::other),
            RecoveryHost::spawn_for_test,
        );
        let _ = done_tx.send(result);
    });
    let original_pid = ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let child = command::blocking::Command::new(std::env::current_exe().unwrap())
        .creation_flags(0)
        .args(["--exact", "local_tty::windows::recovery_server::tests::real_conpty_survives_an_abrupt_client_process_exit", "--nocapture"])
        .env(CLIENT_NAME_ENV, &name)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(29), "client failed: {}", String::from_utf8_lossy(&child.stderr));

    let mut client = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    assert_eq!(client.pid(), original_pid);
    wait_for_client_marker(&mut client, "KIKITO_RECONNECT_FIRST_");
    client.send_input(b"echo KIKITO_RECONNECT_SECOND_%RANDOM%\r".to_vec()).unwrap();
    wait_for_client_marker(&mut client, "KIKITO_RECONNECT_SECOND_");
    client.close().unwrap();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
}

fn drive_bridge(pty: &mut Pty, command: &[u8], marker: &str) {
    let mut poll = mio::Poll::new().unwrap();
    pty.register(&poll, mio::Interest::READABLE | mio::Interest::WRITABLE).unwrap();
    let mut events = mio::Events::with_capacity(4);
    let mut written = 0;
    let mut output = Vec::new();
    let deadline = instant::Instant::now() + Duration::from_secs(15);
    let mut readable = false;
    let mut writable = false;
    loop {
        while writable && written < command.len() {
            match pty.writer().write(&command[written..]) {
                Ok(0) => panic!("bridge input closed"),
                Ok(len) => written += len,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => writable = false,
                Err(error) => panic!("bridge input failed: {error}"),
            }
        }
        while readable {
            let mut bytes = [0; 4096];
            match pty.reader().read(&mut bytes) {
                Ok(0) => panic!("bridge output closed"),
                Ok(len) => output.extend_from_slice(&bytes[..len]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => readable = false,
                Err(error) => panic!("bridge output failed: {error}"),
            }
        }
        if written == command.len()
            && String::from_utf8_lossy(&output).split(marker).skip(1).any(|tail| tail.starts_with(|c: char| c.is_ascii_digit()))
        {
            pty.deregister(&poll).unwrap();
            return;
        }
        assert!(instant::Instant::now() < deadline, "timed out waiting for bridge output");
        poll.poll(&mut events, Some(Duration::from_millis(50))).unwrap();
        for event in &events {
            readable |= event.is_readable();
            writable |= event.is_writable();
        }
    }
}

#[test]
fn bridge_disconnects_and_reattaches_to_the_same_conpty() {
    let name = format!(r"\\.\pipe\kikito-recovery-bridge-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let server_name = name.clone();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = serve_with(&server_name, [9; 32], options(), |pid| ready_tx.send(pid).map_err(io::Error::other), RecoveryHost::spawn_for_test);
        let _ = done_tx.send(result);
    });
    let original_pid = ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let endpoint = RecoveryEndpoint { pipe_name: name, token: [9; 32], shell_starter: options().shell_starter };
    let (events, _rx) = super::super::mio_channel::channel();
    let mut pty = Pty(PtyInner::Recovery(RecoveryPty::connect(&endpoint, events.clone(), None).unwrap()));
    assert_eq!(pty.get_pid(), original_pid);
    assert!(!pty.kill_on_io_error());
    pty.on_resize(&crate::SizeInfo::new_without_font_metrics(23, 79));
    drive_bridge(&mut pty, b"echo KIKITO_BRIDGE_FIRST_%RANDOM%\r", "KIKITO_BRIDGE_FIRST_");
    assert_eq!(pty.lost_output_bytes(), 0);
    drop(pty);

    let size = crate::SizeInfo::new_without_font_metrics(23, 79);
    let mut pty = Pty(PtyInner::Recovery(RecoveryPty::connect(&endpoint, events, Some(&size)).unwrap()));
    assert_eq!(pty.get_pid(), original_pid);
    drive_bridge(&mut pty, b"echo KIKITO_BRIDGE_SECOND_%RANDOM%\r", "KIKITO_BRIDGE_SECOND_");
    pty.kill().unwrap();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
}

#[test]
fn closed_shell_removes_only_its_own_saved_endpoint() {
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    let options = options();
    let endpoint = RecoveryEndpoint::prepare(options.shell_starter.clone()).unwrap();
    endpoint.save(&store, "1234abcd").unwrap();
    let server_name = endpoint.pipe_name.clone();
    let server_directory = directory.path().to_owned();
    let init = HostInit { token: endpoint.token, options, store_key: Some("1234abcd".to_owned()) };
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let store = RecoveryStore::new(server_directory);
        let result = serve_with_cleanup(&server_name, init, Some(&store), |pid| ready_tx.send(pid).map_err(io::Error::other), RecoveryHost::spawn_for_test);
        let _ = done_tx.send(result);
    });
    ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let client = RecoveryClient::connect(OsStr::new(&endpoint.pipe_name), &endpoint.token, 0, 15_000).unwrap();
    client.close().unwrap();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap();
    assert_eq!(RecoveryEndpoint::load(&store, "1234abcd").err().unwrap().kind(), io::ErrorKind::NotFound);
}

#[test]
fn failed_host_connection_notifies_the_event_loop_without_claiming_shell_exit() {
    let name = format!(r"\\.\pipe\kikito-recovery-disconnect-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    let server = std::thread::spawn(move || {
        pipe.connect().unwrap();
        assert!(matches!(Request::read_from(&mut pipe).unwrap(), Request::Attach { .. }));
        Response::Attached { shell_pid: 123 }.write_to(&mut pipe).unwrap();
    });
    let client = RecoveryClient::connect(OsStr::new(&name), &[9; 32], 0, 15_000).unwrap();
    let (events, receiver) = super::super::mio_channel::channel();
    let _bridge = RecoveryBridge::new(client, events).unwrap();
    server.join().unwrap();
    let deadline = instant::Instant::now() + Duration::from_secs(10);
    loop {
        match receiver.try_recv() {
            Ok(crate::writeable_pty::Message::PtyDisconnected) => break,
            Ok(other) => panic!("unexpected event: {other:?}"),
            Err(mpsc::TryRecvError::Empty) if instant::Instant::now() < deadline => std::thread::yield_now(),
            Err(error) => panic!("bridge did not report its connection failure: {error}"),
        }
    }
}

#[test]
fn bridge_signals_a_gap_between_bootstrap_and_recent_output() {
    let name = format!(r"\\.\pipe\kikito-recovery-gap-test-{}-{}", std::process::id(), NEXT_PIPE.fetch_add(1, Ordering::Relaxed));
    let mut pipe = RestrictedPipe::create(&name).unwrap();
    let session = Arc::new(Mutex::new(RecoverySession::with_prefix([9; 32], 4, 3)));
    session.lock().unwrap().append(b"abcdefghij").unwrap();
    let (commands, _rx) = mpsc::sync_channel(1);
    let server = std::thread::spawn(move || {
        pipe.connect().unwrap();
        serve_connection(&mut pipe, RecoveryConnection::new(session, 123), &commands).unwrap()
    });
    let endpoint = RecoveryEndpoint { pipe_name: name, token: [9; 32], shell_starter: options().shell_starter };
    let (events, receiver) = super::super::mio_channel::channel();
    let mut pty = Pty(PtyInner::Recovery(RecoveryPty::connect(&endpoint, events, None).unwrap()));
    let mut poll = mio::Poll::new().unwrap();
    pty.register(&poll, mio::Interest::READABLE).unwrap();
    let mut events = mio::Events::with_capacity(4);
    let deadline = instant::Instant::now() + Duration::from_secs(10);
    let mut output = Vec::new();
    while output.len() < 8 {
        assert!(instant::Instant::now() < deadline, "timed out waiting for gap output");
        poll.poll(&mut events, Some(Duration::from_millis(50))).unwrap();
        for event in &events {
            if event.is_readable() {
                let mut bytes = [0; 32];
                match pty.reader().read(&mut bytes) {
                    Ok(len) => output.extend_from_slice(&bytes[..len]),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                    Err(error) => panic!("bridge read failed: {error}"),
                }
            }
        }
    }
    assert_eq!(output, b"abc\x18ghij");
    assert_eq!(pty.lost_output_bytes(), 3);
    assert!(matches!(receiver.try_recv(), Ok(crate::writeable_pty::Message::RecoveryOutputLost(3))));
    pty.deregister(&poll).unwrap();
    pty.kill().unwrap();
    assert_eq!(server.join().unwrap(), ConnectionEnd::CloseRequested);
}

#[test]
fn separate_worker_keeps_the_shell_after_frontend_process_exits() {
    const WORKER_ENV: &str = "KIKITO_RECOVERY_PROCESS_TEST_WORKER";
    const FRONTEND_ENV: &str = "KIKITO_RECOVERY_PROCESS_TEST_FRONTEND";
    const TEST_NAME: &str = "local_tty::windows::recovery_server::tests::separate_worker_keeps_the_shell_after_frontend_process_exits";

    if let Some(name) = std::env::var_os(WORKER_ENV) {
        run_from_stdio_with(&name.to_string_lossy(), RecoveryHost::spawn_for_test).unwrap();
        return;
    }
    if let Some(name) = std::env::var_os(FRONTEND_ENV) {
        let mut client = RecoveryClient::connect(&name, &[9; 32], 0, 15_000).unwrap();
        assert_ne!(client.pid(), 0);
        client.send_input(b"powershell.exe -NoProfile -NonInteractive -Command \"Write-Output ('KIKITO_ACTIVE_START_' + (Get-Random)); Start-Sleep -Seconds 5; Write-Output ('KIKITO_ACTIVE_DONE_' + (Get-Random))\"\r".to_vec()).unwrap();
        wait_for_client_marker(&mut client, "KIKITO_ACTIVE_START_");
        std::process::exit(29);
    }

    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    let options = options();
    let endpoint = RecoveryEndpoint::prepare(options.shell_starter.clone()).unwrap();
    struct WorkerGuard(std::process::Child);
    impl Drop for WorkerGuard {
        fn drop(&mut self) {
            if matches!(self.0.try_wait(), Ok(None)) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }
    let mut worker = WorkerGuard(command::blocking::Command::new(std::env::current_exe().unwrap())
        .creation_flags(0)
        .args(["--exact", TEST_NAME, "--nocapture"])
        .env(WORKER_ENV, &endpoint.pipe_name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap());
    let init = HostInit { token: [9; 32], options, store_key: None };
    recovery_bootstrap::write_message(worker.0.stdin.as_mut().unwrap(), &init).unwrap();
    drop(worker.0.stdin.take());
    let stdout = worker.0.stdout.take().unwrap();
    let (pid_tx, pid_rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut output = BufReader::new(stdout);
        let result = (|| -> io::Result<u32> {
            let mut line = String::new();
            loop {
                line.clear();
                if output.read_line(&mut line)? == 0 {
                    return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
                }
                if line.contains("running 1 test") {
                    break;
                }
            }
            let mut bytes = [0; 4];
            output.read_exact(&mut bytes)?;
            Ok(u32::from_le_bytes(bytes))
        })();
        let _ = pid_tx.send(result);
        let _ = io::copy(&mut output, &mut io::sink());
    });
    let shell_pid = pid_rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap();
    assert_ne!(shell_pid, 0);

    let frontend = command::blocking::Command::new(std::env::current_exe().unwrap())
        .creation_flags(0)
        .args(["--exact", TEST_NAME, "--nocapture"])
        .env(FRONTEND_ENV, &endpoint.pipe_name)
        .output()
        .unwrap();
    assert_eq!(frontend.status.code(), Some(29));
    let mut client = RecoveryClient::connect(OsStr::new(&endpoint.pipe_name), &[9; 32], 0, 15_000).unwrap();
    assert_eq!(client.pid(), shell_pid);
    wait_for_client_marker(&mut client, "KIKITO_ACTIVE_DONE_");
    client.send_input(b"echo KIKITO_PROCESS_SECOND_%RANDOM%\r".to_vec()).unwrap();
    wait_for_client_marker(&mut client, "KIKITO_PROCESS_SECOND_");
    client.close().unwrap();
    let deadline = instant::Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(status) = worker.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(instant::Instant::now() < deadline, "worker did not stop after terminal close");
        std::thread::sleep(Duration::from_millis(25));
    }
}
