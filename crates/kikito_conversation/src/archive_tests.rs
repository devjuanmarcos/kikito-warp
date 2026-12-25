use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{Archive, Author, Results, without_markup};

struct Folder {
    root: TempDir,
}

impl Folder {
    fn new() -> Self {
        Self {
            root: TempDir::new().unwrap(),
        }
    }

    fn claude(&self) -> PathBuf {
        self.root.path().join("claude")
    }

    fn transcript(&self, name: &str) -> PathBuf {
        self.claude().join("projects").join(name)
    }

    fn write(&self, name: &str, lines: &[String]) {
        let path = self.transcript(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
    }

    fn search(&self, query: &str) -> Results {
        let mut archive = Archive::load(self.root.path().join("busca"));
        archive.refresh(&self.claude()).unwrap();
        archive.search(&self.claude(), query, 50, |_| true)
    }
}

fn line(kind: &str, id: &str, minute: u32, content: Value) -> Value {
    json!({
        "type": kind,
        "uuid": id,
        "timestamp": format!("2026-12-20T15:{minute:02}:00.000Z"),
        "cwd": "/loja",
        "message": { "role": kind, "content": content },
    })
}

fn person(id: &str, minute: u32, text: &str) -> String {
    line("user", id, minute, json!(text)).to_string()
}

fn claude(id: &str, minute: u32, text: &str) -> String {
    line(
        "assistant",
        id,
        minute,
        json!([{ "type": "text", "text": text }]),
    )
    .to_string()
}

fn title(text: &str) -> String {
    format!(r#"{{"type":"custom-title","customTitle":"{text}","sessionId":"s"}}"#)
}

fn sessions(results: &Results) -> Vec<&str> {
    results
        .conversations
        .iter()
        .map(|found| found.session.as_str())
        .collect()
}

#[test]
fn finds_every_word_without_accents_in_any_order() {
    let folder = Folder::new();
    folder.write(
        "-loja/a.jsonl",
        &[
            person("1", 1, "arruma a conexão do banco"),
            claude("2", 2, "A CONEXÃO caía por causa da porta."),
        ],
    );
    folder.write("-loja/b.jsonl", &[person("3", 3, "só a porta")]);

    assert_eq!(sessions(&folder.search("porta conexao")), ["a"]);
    assert_eq!(sessions(&folder.search("porta")), ["b", "a"]);
    assert_eq!(folder.search("nada disso").total, 0);
}

#[test]
fn marks_the_words_in_the_excerpt() {
    let folder = Folder::new();
    let long = format!(
        "{} a Porta\n\nnova {}",
        "antes ".repeat(40),
        "fim ".repeat(90)
    );
    folder.write("-loja/a.jsonl", &[claude("1", 1, &long)]);
    let results = folder.search("porta");
    let excerpt = &results.conversations[0].excerpts[0];
    let marked: String = excerpt
        .marks
        .iter()
        .map(|mark| excerpt.text.chars().nth(*mark).unwrap())
        .collect();

    assert_eq!(marked, "Porta");
    assert_eq!(excerpt.author, Author::Claude);
    assert!(excerpt.text.starts_with("…antes"));
    assert!(excerpt.text.contains("Porta nova"));
    assert!(excerpt.text.ends_with('…'));
}

#[test]
fn only_what_was_said_is_searched() {
    let folder = Folder::new();
    let mut agent = line(
        "assistant",
        "1",
        1,
        json!([{ "type": "text", "text": "segredo" }]),
    );
    agent["isSidechain"] = json!(true);
    let mut notice = line("user", "2", 2, json!("segredo"));
    notice["origin"] = json!({ "kind": "task-notification" });
    let result = line(
        "user",
        "3",
        3,
        json!([{ "type": "tool_result", "tool_use_id": "t", "content": "segredo" }]),
    );
    let reminder = person("4", 4, "<system-reminder>segredo</system-reminder>\noi");
    folder.write(
        "-loja/a.jsonl",
        &[
            agent.to_string(),
            notice.to_string(),
            result.to_string(),
            reminder,
        ],
    );

    assert_eq!(folder.search("segredo").total, 0);
    assert_eq!(folder.search("oi").total, 1);
}

#[test]
fn finds_what_was_typed_while_claude_worked() {
    let folder = Folder::new();
    let queued = |id: &str, kind: &str, prompt: Value| {
        json!({
            "type": "attachment",
            "uuid": id,
            "timestamp": "2026-12-20T15:00:00.000Z",
            "cwd": "/loja",
            "attachment": {
                "type": "queued_command",
                "commandMode": "prompt",
                "prompt": prompt,
                "origin": { "kind": kind },
            },
        })
        .to_string()
    };
    folder.write(
        "-loja/a.jsonl",
        &[
            queued("1", "human", json!("troca a porta")),
            queued(
                "2",
                "human",
                json!([{ "type": "text", "text": "troca a cor" }]),
            ),
            queued("3", "peer", json!("troca o nome")),
        ],
    );

    assert_eq!(folder.search("porta").total, 1);
    assert_eq!(folder.search("cor").total, 1);
    assert_eq!(folder.search("nome").total, 0);
}

#[test]
fn a_branch_repeats_only_what_is_new_in_it() {
    let folder = Folder::new();
    let common = person("1", 1, "banco");
    folder.write("-loja/a.jsonl", std::slice::from_ref(&common));
    folder.write(
        "-loja/b.jsonl",
        &[
            r#"{"type":"derived-from","sessions":[{"id":"a","via":"fork"}]}"#.to_owned(),
            common,
            person("2", 2, "porta"),
        ],
    );

    assert_eq!(sessions(&folder.search("banco")), ["a"]);
    assert_eq!(sessions(&folder.search("porta")), ["b"]);
}

#[test]
fn a_title_finds_the_conversation() {
    let folder = Folder::new();
    folder.write("-loja/a.jsonl", &[person("1", 1, "oi"), title("Migração")]);
    let results = folder.search("migracao");

    assert_eq!(results.conversations[0].name, "Migração");
    assert_eq!(results.conversations[0].matches, 0);
    assert!(results.conversations[0].excerpts.is_empty());
}

#[test]
fn an_empty_search_lists_the_latest_conversations() {
    let folder = Folder::new();
    folder.write(
        "-loja/a.jsonl",
        &[person("1", 1, "/model"), person("2", 2, "primeiro pedido")],
    );
    folder.write("-loja/b.jsonl", &[person("3", 3, "outro")]);
    let results = folder.search("  ");

    assert_eq!(sessions(&results), ["b", "a"]);
    assert_eq!(results.conversations[1].name, "primeiro pedido");
    assert_eq!(results.conversations[1].folder, PathBuf::from("/loja"));
}

#[test]
fn the_limit_keeps_the_newest_and_the_total() {
    let folder = Folder::new();
    folder.write("-loja/a.jsonl", &[person("1", 1, "porta")]);
    folder.write("-loja/b.jsonl", &[person("2", 2, "porta")]);
    let mut archive = Archive::load(folder.root.path().join("busca"));
    archive.refresh(&folder.claude()).unwrap();
    let results = archive.search(&folder.claude(), "porta", 1, |_| true);
    let none = archive.search(&folder.claude(), "porta", 1, |_| false);

    assert_eq!(sessions(&results), ["b"]);
    assert_eq!(results.total, 2);
    assert_eq!(none.total, 0);
}

#[test]
fn the_conversations_of_several_accounts_come_together() {
    let (usual, work) = (Folder::new(), Folder::new());
    usual.write("-loja/a.jsonl", &[person("1", 1, "porta")]);
    usual.write("-loja/b.jsonl", &[person("2", 3, "porta")]);
    work.write("-loja/c.jsonl", &[person("3", 2, "porta")]);
    let mut archive = Archive::load(usual.root.path().join("busca"));
    let results = [&usual, &work].map(|folder| {
        archive.refresh(&folder.claude()).unwrap();
        archive.search(&folder.claude(), "porta", 50, |_| true)
    });

    let joined = Results::join(results, 2);
    assert_eq!(sessions(&joined), ["b", "c"]);
    assert_eq!(joined.total, 3);
    assert_eq!(joined.conversations[1].claude, work.claude());
}

#[test]
fn a_deleted_conversation_is_no_longer_found() {
    let folder = Folder::new();
    folder.write("-loja/a.jsonl", &[person("1", 1, "porta")]);
    assert_eq!(folder.search("porta").total, 1);
    fs::remove_file(folder.transcript("-loja/a.jsonl")).unwrap();

    assert_eq!(folder.search("porta").total, 0);
    let copies = fs::read_dir(folder.root.path().join("busca")).unwrap();
    assert_eq!(copies.count(), 0);
}

#[test]
fn previews_lose_the_markup_but_keep_the_words() {
    let text = "## Código\n**Pronto**: veja [tools.rs](crates/tools.rs:10) e `a[0]` * 2 [x] #137";
    assert_eq!(
        without_markup(text),
        " Código\nPronto: veja tools.rs e a[0] * 2 [x] #137\n"
    );
}
