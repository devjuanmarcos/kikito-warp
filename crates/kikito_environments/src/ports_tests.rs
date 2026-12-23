use super::*;

/// Answers one request with `response`.
fn serve(response: &'static str) -> u16 {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 512];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(response.as_bytes());
    });
    port
}

#[test]
fn sees_a_busy_port_and_suggests_another() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(port_open(port));
    assert!(!port_free(port));
    let free = suggest_port(port, &HashSet::from([port + 1])).unwrap();
    assert!(free > port + 1);
    assert!(port_free(free));
}

#[test]
fn finds_the_program_on_a_port() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    if cfg!(windows) {
        assert_eq!(listening_pid(port), Some(std::process::id()));
        let owner = port_owner(port).unwrap();
        assert_eq!(owner.pid, std::process::id());
        assert!(owner.folder.is_some());
    }
}

#[test]
fn an_address_is_ready_when_it_answers_without_an_error() {
    let ok = serve("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    assert!(http_ready(&format!("http://localhost:{ok}/")));
    let login = serve("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n");
    assert!(http_ready(&format!("http://localhost:{login}/")));
    let failing = serve("HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n");
    assert!(!http_ready(&format!("http://localhost:{failing}/")));
    assert!(!http_ready("http://example.com/"));
    assert!(!http_ready("não é endereço"));
}

#[test]
fn netstat_is_read_in_any_language() {
    let listing = "\
  Proto  Endereço local          Endereço externo        Estado           PID
  TCP    127.0.0.1:3012          127.0.0.1:51000         ESTABLISHED      77
  TCP    0.0.0.0:3012            0.0.0.0:0               ESCUTANDO        4321
  TCP    [::]:13012              [::]:0                  ESCUTANDO        9
  UDP    0.0.0.0:3012            *:*                                      5";
    assert_eq!(pid_from_netstat(listing, 3012), Some(4321));
    assert_eq!(pid_from_netstat(listing, 3013), None);
}
