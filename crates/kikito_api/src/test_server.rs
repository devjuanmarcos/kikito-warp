//! A local HTTP server for the tests.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::JoinHandle;

/// Gives `answers`, each a status line and headers separated by `\n`, a blank line and the body,
/// and returns what it received.
pub(crate) fn serve(answers: Vec<String>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let thread = std::thread::spawn(move || {
        answers
            .into_iter()
            .map(|answer| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut received, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if line.trim().is_empty() {
                        break;
                    }
                    received.push_str(&line);
                }
                let mut content = vec![0; length];
                reader.read_exact(&mut content).unwrap();
                received.push_str(&String::from_utf8(content).unwrap());
                let (head, body) = answer.split_once("\n\n").unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    head.replace('\n', "\r\n"),
                    body.len()
                )
                .unwrap();
                received
            })
            .collect()
    });
    (address, thread)
}

pub(crate) fn ok(body: &str) -> String {
    format!("200 OK\nContent-Type: application/json\n\n{body}")
}
