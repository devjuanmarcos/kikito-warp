//! The tools against a real browser. Only on GitHub's machines, where starting one is harmless.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Child, Command, Stdio};

use super::*;

const BROWSERS: [&str; 4] = [
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    "/usr/bin/google-chrome",
    "/usr/bin/microsoft-edge",
];

pub(super) struct RealBrowser {
    process: Child,
    pub(super) endpoint: String,
    _profile: tempfile::TempDir,
}

impl RealBrowser {
    pub(super) fn start() -> Option<Self> {
        std::env::var_os("GITHUB_ACTIONS")?;
        let program = BROWSERS
            .into_iter()
            .find(|path| PathBuf::from(path).is_file())?;
        let profile = tempfile::tempdir().unwrap();
        let process = Command::new(program)
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--disable-gpu",
            ])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        let port = loop {
            let file = fs::read_to_string(profile.path().join(PORT_FILE));
            if let Some(port) = file.ok().as_deref().and_then(parse_port_file) {
                break port;
            }
            assert!(Instant::now() < deadline, "o navegador não abriu");
            thread::sleep(Duration::from_millis(100));
        };
        Some(Self {
            process,
            endpoint: format!("http://127.0.0.1:{port}"),
            _profile: profile,
        })
    }

    pub(super) fn pages(&self) -> Vec<PageTarget> {
        list_pages(&self.endpoint).unwrap()
    }
}

impl Drop for RealBrowser {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub(super) fn new_tab(endpoint: &str, url: &str) -> String {
    let page: Value = http_client()
        .unwrap()
        .put(format!("{endpoint}/json/new?{url}"))
        .send()
        .unwrap()
        .json()
        .unwrap();
    page["id"].as_str().unwrap().to_owned()
}

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Teste</title>
<meta name=viewport content="width=device-width">
<button id=salvar onclick="setTimeout(() => aviso.textContent = 'Salvo com sucesso', 30)">Salvar</button>
<button onclick="lugar.innerHTML = '<button>Enviar</button>'">Trocar</button>
<span id=lugar><button>Enviar</button></span>
<a href="/devagar">Devagar</a>
<input id=nome style="position:absolute;left:100px;top:200px;width:200px;height:30px">
<p id=aviso></p>
<table><tr><td id=quem>Ana</td><td><button>Excluir</button></td></tr></table>"#;

/// A site where `/devagar` takes a while to answer.
pub(super) fn site() -> String {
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
                let slow = first.contains("/devagar");
                if slow {
                    thread::sleep(Duration::from_millis(600));
                }
                let body = if slow {
                    "<title>Chegou</title>ok"
                } else {
                    PAGE
                };
                let _ = write!(
                    request.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    address
}

#[test]
fn the_tools_drive_a_real_browser() {
    let Some(browser) = RealBrowser::start() else {
        return;
    };
    let target = new_tab(&browser.endpoint, "about:blank");
    let run = |tool: fn(&Value) -> ToolResult, mut arguments: Value| -> Value {
        arguments["endpoint"] = json!(browser.endpoint);
        arguments["target_id"] = json!(target);
        let started = Instant::now();
        let output = tool(&arguments).unwrap_or_else(|error| panic!("{arguments}: {error}"));
        println!("{:?} {arguments}", started.elapsed());
        serde_json::from_str(&output).unwrap_or(json!(output))
    };
    let site = site();
    let page = run(navigate, json!({ "url": site }));
    assert_eq!(page["title"], "Teste");

    let page = run(read, json!({}));
    let number = |label: &str| {
        let elements = page["elements"].as_array().unwrap();
        let element = elements.iter().find(|element| element["label"] == label);
        element.unwrap()["ref"].clone()
    };
    let saved = run(click, json!({ "ref": number("Salvar") }));
    assert_eq!(
        saved["changed"]["text_added"],
        json!(["Salvo com sucesso"]),
        "{saved}"
    );

    // The number survives the page replacing the button by an equal one.
    run(click, json!({ "ref": number("Trocar") }));
    run(click, json!({ "ref": number("Enviar") }));
    assert_eq!(run(read, json!({}))["elements"], page["elements"]);

    // The row shows someone else, and later the document is another one.
    let refused = |number: &Value| {
        click(&json!({ "endpoint": browser.endpoint, "target_id": target, "ref": number }))
            .unwrap_err()
    };
    run(eval, json!({ "expression": "quem.textContent = 'Bia'" }));
    let error = refused(&number("Excluir"));
    assert!(error.contains("mudou") && error.contains("Bia"), "{error}");
    run(read, json!({}));
    run(click, json!({ "ref": number("Excluir") }));
    run(navigate, json!({ "url": "reload" }));
    let reloaded = run(read, json!({}));
    assert!(reloaded["elements"][0]["ref"].as_u64() > number("Excluir").as_u64());
    let error = refused(&number("Salvar"));
    assert!(error.contains("não existe mais"), "{error}");

    let typed = run(type_text, json!({ "x": 150, "y": 215, "text": "Ana" }));
    assert_eq!(typed["value"], "Ana", "{typed}");
    assert!(typed["field"].as_str().unwrap().contains("nome"), "{typed}");

    let followed = run(click, json!({ "label": "Devagar" }));
    assert_eq!(followed["title"], "Chegou", "{followed}");
    assert!(followed["changed"].is_string(), "{followed}");
    let back = run(navigate, json!({ "url": "back" }));
    assert_eq!(back["title"], "Teste");
    run(wait, json!({ "text": "Trocar" }));
    run(console, json!({}));
    let screen = run(resize, json!({ "device": "celular" }));
    assert_eq!(screen["screen"]["width"], 390, "{screen}");
    run(press, json!({ "key": "Tab" }));

    run(close, json!({}));
    assert!(browser.pages().iter().all(|page| page.id != target));
}
