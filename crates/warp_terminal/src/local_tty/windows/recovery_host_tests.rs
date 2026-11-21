use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;

use super::*;
use crate::local_tty::shell::{DirectShellStarter, ShellStarter};
use crate::shell::ShellType;

fn test_options() -> PtyOptions {
    let shell = std::env::var_os("COMSPEC").map(PathBuf::from).unwrap();
    PtyOptions {
        size: crate::SizeInfo::new_without_font_metrics(24, 80),
        window_id: None,
        shell_starter: ShellStarter::Direct(DirectShellStarter::new_for_test(
            ShellType::PowerShell,
            shell,
            vec!["/Q".into(), "/K".into()],
        )),
        start_dir: None,
        env_vars: HashMap::new(),
        enable_ssh_wrapper: false,
        reuse_ssh_control_master: false,
        shell_debug_mode: false,
        honor_ps1: false,
        node_version_chip_enabled: false,
        close_fds: true,
    }
}

#[test]
fn bootstrap_round_trip_preserves_real_shell_options() {
    let options = test_options();
    let session_id = options.shell_starter.session_id();
    let init = super::super::recovery_server::HostInit { token: [7; 32], options, store_key: Some("1234".to_owned()) };
    let mut bytes = Vec::new();
    super::super::recovery_bootstrap::write_message(&mut bytes, &init).unwrap();
    let restored: super::super::recovery_server::HostInit =
        super::super::recovery_bootstrap::read_message(&mut bytes.as_slice()).unwrap();
    assert_eq!(restored.token, [7; 32]);
    assert_eq!(restored.store_key.as_deref(), Some("1234"));
    assert_eq!(restored.options.shell_starter.session_id(), session_id);
    assert_eq!(restored.options.size.rows(), 24);
    assert_eq!(restored.options.size.columns(), 80);
}

fn wait_for_generated_output(
    session: &Mutex<RecoverySession>,
    changed: &Condvar,
    lease: u64,
    marker: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut state = session.lock().unwrap();
    let mut collected = Vec::new();
    loop {
        let mut bytes = [0; 4096];
        let read = state.read(lease, &mut bytes).unwrap();
        collected.extend_from_slice(&bytes[..read.len]);
        let text = String::from_utf8_lossy(&collected);
        if text.split(marker).skip(1).any(|tail| tail.starts_with(|c: char| c.is_ascii_digit())) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for generated terminal output");
        let (next, timeout) = changed.wait_timeout(state, remaining).unwrap();
        assert!(!timeout.timed_out(), "timed out waiting for terminal output");
        state = next;
    }
}

#[test]
fn actual_conpty_keeps_the_same_shell_during_client_reconnection() {
    let session = Arc::new(Mutex::new(RecoverySession::new([1; 32], 128 * 1024)));
    let changed = Arc::new(Condvar::new());
    let host = RecoveryHost::spawn_for_test(test_options(), session.clone(), changed.clone()).unwrap();
    let pid = host.pid;
    let first = session.lock().unwrap().attach(&[1; 32], 0).unwrap();
    host.commands.send(Action::Input(b"echo KIKITO_FIRST_%RANDOM%\r".to_vec())).unwrap();
    assert!(session.lock().unwrap().detach(first));
    let second = session.lock().unwrap().attach(&[1; 32], 0).unwrap();
    wait_for_generated_output(&session, &changed, second, "KIKITO_FIRST_");

    host.commands.send(Action::Input(b"echo KIKITO_SECOND_%RANDOM%\r".to_vec())).unwrap();
    wait_for_generated_output(&session, &changed, second, "KIKITO_SECOND_");
    assert_eq!(host.pid, pid);
    host.commands.send(Action::Close).unwrap();
    let (finished_tx, finished_rx) = mpsc::channel();
    std::thread::spawn(move || {
        finished_tx.send(host.thread.join()).unwrap();
    });
    finished_rx.recv_timeout(Duration::from_secs(15)).unwrap().unwrap().unwrap();
}
