//! The loopback DevTools port agents use to reach the project browser.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result};

/// File in the browser profile whose first line is the DevTools port.
const PORT_FILE: &str = "DevToolsActivePort";
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);

/// Picks a free port and records it in the profile. Chromium can pick one itself, but then marks
/// every page as automated (`navigator.webdriver`), and sites lock the user out of their own
/// browser.
///
/// Every process sharing a profile must start it with the same arguments, so a browser that is
/// already running keeps its port.
pub(super) fn agent_port(profile_dir: &Path) -> Result<u16> {
    let file = profile_dir.join(PORT_FILE);
    let recorded = std::fs::read_to_string(&file)
        .ok()
        .and_then(|contents| contents.lines().next()?.trim().parse().ok())
        .filter(|port| *port != 0);
    let port = match recorded {
        Some(port) if is_free(port) || serves_devtools(port) => port,
        Some(_) | None => TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.local_addr())
            .context("find a free DevTools port")?
            .port(),
    };
    std::fs::write(&file, format!("{port}\n")).context("record the DevTools port")?;
    Ok(port)
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn serves_devtools(port: u16) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, PROBE_TIMEOUT) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let request = format!(
        "GET /json/version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut response = Vec::new();
    let mut chunk = [0; 1024];
    while response.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => response.extend_from_slice(&chunk[..read]),
        }
        if String::from_utf8_lossy(&response).contains("webSocketDebuggerUrl") {
            return true;
        }
    }
    false
}

#[cfg(test)]
#[path = "browser_devtools_tests.rs"]
mod tests;
