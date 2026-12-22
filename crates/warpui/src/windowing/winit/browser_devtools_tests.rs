use super::*;

#[test]
fn a_new_profile_records_a_concrete_port() {
    let dir = tempfile::tempdir().unwrap();
    let port = agent_port(dir.path()).unwrap();
    assert_ne!(port, 0);
    let recorded = std::fs::read_to_string(dir.path().join(PORT_FILE)).unwrap();
    assert_eq!(recorded.trim(), port.to_string());
}

#[test]
fn a_port_taken_by_something_else_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let taken = listener.local_addr().unwrap().port();
    std::fs::write(dir.path().join(PORT_FILE), format!("{taken}\n")).unwrap();
    assert_ne!(agent_port(dir.path()).unwrap(), taken);
}

#[test]
fn a_running_browser_keeps_its_port() {
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::fs::write(dir.path().join(PORT_FILE), format!("{port}\n")).unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 1024]);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\n\r\n{\"webSocketDebuggerUrl\":\"ws://\"}")
            .unwrap();
    });
    assert_eq!(agent_port(dir.path()).unwrap(), port);
    server.join().unwrap();
}
