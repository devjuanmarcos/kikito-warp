//! The test browser through the real program, as agents use it. Only on GitHub's machines, where
//! starting a browser is harmless.
#![cfg(windows)]
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_kikito-browser");

fn on_github() -> bool {
    std::env::var_os("GITHUB_ACTIONS").is_some()
}

/// Shown even when the test passes, which `println!` is not.
fn log(line: &str) {
    let _ = writeln!(io::stderr(), "[medida] {line}");
}

/// An agent: one MCP server, spoken to through its streams.
struct Agent {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Agent {
    fn start(local: &Path) -> Self {
        let mut process = Command::new(PROGRAM)
            .arg("mcp")
            .env("LOCALAPPDATA", local)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()),
            process,
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Result<String, String> {
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": tool, "arguments": arguments },
        });
        writeln!(self.input, "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        let result = &reply["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{reply}"))
            .to_owned();
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }

    fn json(&mut self, tool: &str, arguments: Value) -> Value {
        let text = self.call(tool, arguments).unwrap();
        serde_json::from_str(&text).unwrap_or(json!(text))
    }

    /// Leaves as an agent does, and returns how long that took.
    fn leave(mut self) -> Duration {
        let started = Instant::now();
        drop(self.input);
        let mut rest = String::new();
        // Ends only when nobody else holds the output, such as the process of the test browser.
        while self.output.read_line(&mut rest).unwrap() > 0 {}
        self.process.wait().unwrap();
        started.elapsed()
    }
}

/// Paths with `quebrada` answer 500, the others show their own path.
fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let mut request = BufReader::new(stream);
                let mut first = String::new();
                let _ = request.read_line(&mut first);
                let mut line = String::new();
                while request.read_line(&mut line).is_ok_and(|read| read > 2) {
                    line.clear();
                }
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                let status = if path.contains("quebrada") {
                    "500 Internal Server Error"
                } else {
                    "200 OK"
                };
                let body = format!(
                    "<!doctype html><meta charset=utf-8><title>{path}</title><h1>{path}</h1>\
                     <button onclick=\"aviso.textContent = 'Salvo'\">Salvar</button><p id=aviso></p>"
                );
                let _ = write!(
                    request.get_mut(),
                    "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    address
}

/// Whether the folder can be deleted, which open programs prevent.
fn is_released(folder: &Path, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    loop {
        if std::fs::remove_dir_all(folder).is_ok() {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn agents_share_the_browser_and_nothing_else() {
    if !on_github() {
        return;
    }
    let local = tempfile::tempdir().unwrap();
    let site = site();
    let mut ana = Agent::start(local.path());
    let mut bia = Agent::start(local.path());

    let started = Instant::now();
    let page = ana.json("browser_open", json!({ "url": site, "test": true }));
    log(&format!(
        "primeira aba, com o navegador fechado: {:?}",
        started.elapsed()
    ));
    assert_eq!(page["title"], "/", "{page}");
    let clicked = ana.json("browser_click", json!({ "label": "Salvar" }));
    assert_eq!(
        clicked["changed"]["text_added"],
        json!(["Salvo"]),
        "{clicked}"
    );
    ana.call(
        "browser_eval",
        json!({ "expression": "document.cookie = 'dono=ana'" }),
    )
    .unwrap();
    assert!(ana.call("browser_screenshot", json!({})).is_ok());
    let screen = ana.json("browser_resize", json!({ "width": 500, "height": 400 }));
    assert_eq!(screen["screen"]["width"], 500, "{screen}");

    let started = Instant::now();
    for _ in 0..50 {
        ana.call("browser_eval", json!({ "expression": "1" }))
            .unwrap();
    }
    log(&format!("cada browser_eval: {:?}", started.elapsed() / 50));

    let started = Instant::now();
    bia.json("browser_open", json!({ "url": site, "test": true }));
    log(&format!(
        "primeira aba de outro agente: {:?}",
        started.elapsed()
    ));
    let cookie = json!({ "expression": "document.cookie" });
    assert!(
        !bia.call("browser_eval", cookie.clone())
            .unwrap()
            .contains("ana")
    );
    assert!(
        ana.call("browser_eval", cookie.clone())
            .unwrap()
            .contains("dono=ana")
    );
    // Neither sees nor reaches the page of the other.
    let theirs = json!({ "target_id": page["target_id"] });
    assert!(bia.call("browser_read", theirs.clone()).is_err());
    assert!(bia.call("browser_close", theirs).is_err());
    let seen = bia.json("browser_status", json!({}));
    assert_eq!(seen["test_pages"].as_array().unwrap().len(), 1, "{seen}");

    // Two contexts of the same agent are two users.
    ana.json("browser_open", json!({ "url": site, "context": "outra" }));
    assert!(!ana.call("browser_eval", cookie).unwrap().contains("ana"));

    let mut urls: Vec<String> = (0..50).map(|index| format!("{site}/{index}")).collect();
    urls[7] = format!("{site}/quebrada");
    let steps = json!([
        { "tool": "browser_click", "arguments": { "label": "Salvar" } },
        { "tool": "browser_wait", "arguments": { "text": "Salvo" } },
        { "tool": "browser_eval", "arguments": { "expression": "document.title" } },
    ]);
    let report = ana.json("browser_batch", json!({ "urls": urls, "steps": steps }));
    log(&format!(
        "50 endereços com 3 passos: {} s",
        report["seconds"]
    ));
    assert_eq!(report["passed"], 49, "{report}");
    assert_eq!(report["failed"][0]["url"], urls[7], "{report}");
    assert!(
        report["failed"][0]["error"]
            .as_str()
            .unwrap()
            .contains("500")
    );
    assert_eq!(report["values"].as_array().unwrap().len(), 49);

    let closed = ana.call("browser_close", json!({ "all": true })).unwrap();
    assert!(closed.starts_with("2 "), "{closed}");
    assert!(ana.leave() < Duration::from_secs(10));
    assert!(bia.json("browser_read", json!({}))["title"].is_string());
    bia.leave();
    // Nobody uses it any more, so nothing of it stays behind.
    let folder = local.path().join("warp").join("KikitoTestes");
    assert!(is_released(&folder, Duration::from_secs(90)));
}

#[test]
fn the_browser_ends_with_its_owner() {
    if !on_github() {
        return;
    }
    let local = tempfile::tempdir().unwrap();
    for _ in 0..5 {
        let mut owner = Command::new(PROGRAM)
            .arg("test-browser")
            .env("LOCALAPPDATA", local.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(owner.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "pronto");
        owner.kill().unwrap();
        owner.wait().unwrap();
        let folder = local.path().join("warp").join("KikitoTestes");
        assert!(is_released(&folder, Duration::from_secs(20)));
    }
}
