use chrono::DateTime;
use kikito_pull_requests::{
    Check, Checks, Lifecycle, LinkedEntry, OpenPullRequests, RepositoryEntry, ReviewDecision,
};

use super::*;

fn pull_request(url: &str) -> PullRequest {
    let at = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    PullRequest {
        reference: Reference::parse(url).unwrap(),
        title: "Cupom de desconto".to_owned(),
        author: "ana".to_owned(),
        lifecycle: Lifecycle::Open,
        draft: false,
        head: "feat/cupom".to_owned(),
        base: "main".to_owned(),
        additions: 3,
        deletions: 1,
        files: 2,
        commits: 1,
        conflict: false,
        review: ReviewDecision::NotNeeded,
        checks: Checks {
            passed: 2,
            failed: 1,
            running: 0,
        },
        open_threads: 1,
        created_at: at,
        updated_at: at,
    }
}

fn comment(body: &str) -> Comment {
    Comment {
        author: "robo".to_owned(),
        body: body.to_owned(),
        at: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
        conclusion: None,
    }
}

#[test]
fn lists_what_can_be_read_and_asks_for_the_account_of_the_rest() {
    let summary = pull_request("https://github.com/loja/api/pull/61");
    let waiting = Reference::parse("https://github.com/empresa/site/pull/4").unwrap();
    let overview = Overview {
        repositories: vec![RepositoryEntry {
            repository: summary.reference.repository.clone(),
            logins: vec!["ana".to_owned()],
            answer: Answer::Ready {
                login: "ana".to_owned(),
                value: OpenPullRequests {
                    total: 3,
                    pull_requests: vec![summary.clone()],
                },
                problem: None,
            },
        }],
        links: vec![summary.reference.clone(), waiting.clone()],
        linked: vec![LinkedEntry {
            reference: waiting,
            logins: vec!["ana".to_owned(), "ana-trabalho".to_owned()],
            answer: Answer::ChooseAccount,
        }],
    };
    let text = describe_overview(Path::new("/projetos/loja"), &overview);
    assert!(
        text.contains("## loja/api · 3 abertos · conta ana"),
        "{text}"
    );
    assert!(text.contains("#61 Cupom de desconto (vinculado)"), "{text}");
    assert!(text.contains("CI falhou em 1 de 3 checks"), "{text}");
    assert!(text.contains("(só os 1 mais recentes)"), "{text}");
    assert!(
        text.contains("empresa/site #4: o usuário precisa escolher"),
        "{text}"
    );
}

#[test]
fn reads_what_is_pending_and_marks_the_words_of_others() {
    let thread = |resolved: bool, body: &str| Thread {
        path: "src/cupom.ts".to_owned(),
        line: Some(7),
        resolved,
        outdated: false,
        comments: vec![comment(body)],
        total: 1,
    };
    let detail = Detail {
        summary: pull_request("https://github.com/loja/api/pull/61"),
        body: "<!-- robô --><b>Resumo</b>".to_owned(),
        threads: vec![thread(false, "falta validar"), thread(true, "nome ruim")],
        comments: vec![comment(&"x".repeat(MAX_COMMENT_CHARS + 1))],
        checks: vec![
            Check {
                name: "testes".to_owned(),
                workflow: Some("CI".to_owned()),
                outcome: CheckOutcome::Failed,
                url: Some("https://github.com/loja/api/actions/runs/1".to_owned()),
            },
            Check {
                name: "lint".to_owned(),
                workflow: None,
                outcome: CheckOutcome::Passed,
                url: None,
            },
        ],
        files: Vec::new(),
    };
    let text = describe_detail(&detail, false);
    assert!(
        text.contains("- CI / testes: falhou https://github.com/loja/api/actions/runs/1"),
        "{text}"
    );
    assert!(!text.contains("lint"), "{text}");
    assert!(text.contains("## Descrição\nResumo\n"), "{text}");
    assert!(text.contains("src/cupom.ts:7 · sem resolver"), "{text}");
    assert!(!text.contains("nome ruim"), "{text}");
    assert!(text.contains("… (cortado)"), "{text}");
    assert!(text.find(NOT_INSTRUCTIONS) < text.find("Resumo"), "{text}");
    assert!(describe_detail(&detail, true).contains("nome ruim"));
}

#[test]
fn refuses_other_links() {
    for url in ["https://github.com/loja/api/issues/3", "loja/api#3", ""] {
        assert!(read(&json!({ "url": url })).is_err(), "{url}");
    }
}
