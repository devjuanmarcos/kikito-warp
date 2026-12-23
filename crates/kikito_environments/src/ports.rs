use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use command::blocking::Command;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
/// Development servers compile the first page on demand.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);
const LOCAL_ADDRESSES: [IpAddr; 2] = [
    IpAddr::V4(Ipv4Addr::LOCALHOST),
    IpAddr::V6(Ipv6Addr::LOCALHOST),
];

fn connect(port: u16) -> Option<TcpStream> {
    LOCAL_ADDRESSES.iter().find_map(|address| {
        TcpStream::connect_timeout(&SocketAddr::new(*address, port), CONNECT_TIMEOUT).ok()
    })
}

pub fn port_open(port: u16) -> bool {
    connect(port).is_some()
}

pub fn port_free(port: u16) -> bool {
    !port_open(port) && TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// The next free port after `port` that is not in `taken`.
pub fn suggest_port(port: u16, taken: &HashSet<u16>) -> Option<u16> {
    (port.checked_add(1)?..=u16::MAX)
        .take(200)
        .find(|candidate| !taken.contains(candidate) && port_free(*candidate))
}

/// Whether a local `http://` address answers. Asking for a login counts as answering.
pub fn http_ready(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    if url.scheme() != "http"
        || !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
    {
        return false;
    }
    let port = url.port_or_known_default().unwrap_or(80);
    http_status(port, &url)
        .is_some_and(|status| (200..400).contains(&status) || status == 401 || status == 403)
}

fn http_status(port: u16, url: &Url) -> Option<u16> {
    let mut stream = connect(port)?;
    stream.set_read_timeout(Some(RESPONSE_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(CONNECT_TIMEOUT)).ok()?;
    let query = url
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let request = format!(
        "GET {}{query} HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        url.path()
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut head = Vec::new();
    let mut buffer = [0; 64];
    while head.len() < 16 {
        match stream.read(&mut buffer).ok()? {
            0 => break,
            count => head.extend_from_slice(&buffer[..count]),
        }
    }
    parse_status(&head)
}

fn parse_status(head: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(head);
    let mut words = text.split_whitespace();
    words.next()?.starts_with("HTTP/").then_some(())?;
    words.next()?.parse().ok()
}

/// The program listening on a port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortOwner {
    pub pid: u32,
    pub program: String,
    pub folder: Option<PathBuf>,
}

pub fn port_owner(port: u16) -> Option<PortOwner> {
    let pid = listening_pid(port)?;
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[Pid::from_u32(pid)]),
        true,
        ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always),
    );
    let process = system.process(Pid::from_u32(pid))?;
    Some(PortOwner {
        pid,
        program: process.name().to_string_lossy().into_owned(),
        folder: process.cwd().map(PathBuf::from),
    })
}

fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(arguments);
    #[cfg(windows)]
    {
        // The wrapper's default flags leave the job, which fails in hosts that forbid it.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command.output().ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(windows)]
fn listening_pid(port: u16) -> Option<u32> {
    pid_from_netstat(&output("netstat", &["-ano"])?, port)
}

#[cfg(target_os = "macos")]
fn listening_pid(port: u16) -> Option<u32> {
    output(
        "lsof",
        &["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-t"],
    )?
    .lines()
    .next()?
    .trim()
    .parse()
    .ok()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn listening_pid(port: u16) -> Option<u32> {
    let listing = output("ss", &["-ltnpH", &format!("sport = :{port}")])?;
    let (_, rest) = listing.split_once("pid=")?;
    rest.split(|character: char| !character.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// Listening sockets are found by their zero peer, because the state column is translated.
#[cfg(any(windows, test))]
fn pid_from_netstat(listing: &str, port: u16) -> Option<u32> {
    let suffix = format!(":{port}");
    listing.lines().find_map(|line| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        let [protocol, local, peer, .., pid] = columns.as_slice() else {
            return None;
        };
        (protocol.eq_ignore_ascii_case("tcp")
            && local.ends_with(&suffix)
            && matches!(*peer, "0.0.0.0:0" | "[::]:0"))
        .then(|| pid.parse().ok())
        .flatten()
    })
}

#[cfg(test)]
#[path = "ports_tests.rs"]
mod tests;
