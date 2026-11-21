use super::*;

fn powershell(script: &str) -> Child {
    command::blocking::Command::new("powershell.exe")
        .creation_flags(0)
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn startup_waits_for_bootstrap_and_reads_binary_pid() {
    let mut child = powershell("$inputStream = [Console]::OpenStandardInput(); while ($inputStream.ReadByte() -ne -1) {}; $outputStream = [Console]::OpenStandardOutput(); $bytes = [BitConverter]::GetBytes([uint32]12345); $outputStream.Write($bytes, 0, $bytes.Length); $outputStream.Flush()");
    assert_eq!(await_ready(&mut child, vec![1_u8, 2, 3], Duration::from_secs(15)).unwrap(), 12345);
    assert!(child.wait().unwrap().success());
}

#[test]
fn startup_times_out_when_host_does_not_reply() {
    let mut child = powershell("Start-Sleep -Seconds 30");
    let result = await_ready(&mut child, (), Duration::from_millis(200));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn uncertain_startup_failure_does_not_terminate_the_host() {
    let mut child = powershell("Start-Sleep -Seconds 30");
    let failure = classify_startup_failure(&mut child, io::Error::from(io::ErrorKind::TimedOut));
    assert!(failure.may_be_running);
    assert_eq!(failure.error.kind(), io::ErrorKind::TimedOut);
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
    let failure = classify_startup_failure(&mut child, io::Error::from(io::ErrorKind::UnexpectedEof));
    assert!(!failure.may_be_running);
}

#[test]
fn saved_endpoint_restores_the_original_shell_identity() {
    use crate::local_tty::shell::{DirectShellStarter, ShellStarter};
    use crate::shell::ShellType;

    let starter = ShellStarter::Direct(DirectShellStarter::new_for_test(
        ShellType::PowerShell,
        std::path::PathBuf::from(std::env::var_os("COMSPEC").unwrap()),
        vec!["/Q".into(), "/K".into()],
    ));
    let session_id = starter.session_id();
    let endpoint = RecoveryEndpoint::prepare(starter).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let store = RecoveryStore::new(directory.path().to_owned());
    endpoint.save(&store, "1234abcd").unwrap();
    let restored = RecoveryEndpoint::load(&store, "1234abcd").unwrap();
    assert_eq!(restored.pipe_name, endpoint.pipe_name);
    assert_eq!(restored.token, endpoint.token);
    assert_eq!(restored.shell_starter.session_id(), session_id);
    assert!(endpoint.save(&store, "1234abcd").is_err());

    let mut invalid = restored;
    invalid.pipe_name = r"\\.\pipe\unrelated".to_owned();
    invalid.save(&store, "abcd1234").unwrap();
    assert_eq!(RecoveryEndpoint::load(&store, "abcd1234").err().unwrap().kind(), io::ErrorKind::InvalidData);

    let other = RecoveryEndpoint::prepare(endpoint.shell_starter.clone()).unwrap();
    assert!(!other.remove_if_matching(&store, "1234abcd").unwrap());
    assert!(RecoveryEndpoint::load(&store, "1234abcd").is_ok());
    assert!(endpoint.remove_if_matching(&store, "1234abcd").unwrap());
    assert!(!endpoint.remove_if_matching(&store, "1234abcd").unwrap());
}
