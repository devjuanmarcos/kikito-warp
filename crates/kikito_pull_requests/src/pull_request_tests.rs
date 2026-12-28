use serde_json::json;

use super::*;

fn node() -> Value {
    json!({
        "number": 61,
        "title": "Cupom de desconto",
        "state": "OPEN",
        "isDraft": false,
        "author": { "login": "ana" },
        "headRefName": "feat/cupom",
        "baseRefName": "main",
        "additions": 312,
        "deletions": 41,
        "changedFiles": 9,
        "mergeable": "MERGEABLE",
        "reviewDecision": "REVIEW_REQUIRED",
        "createdAt": "2026-12-26T10:00:00Z",
        "updatedAt": "2026-12-28T10:00:00Z",
        "reviewThreads": { "nodes": [{ "isResolved": true }, { "isResolved": false }] },
        "commits": { "totalCount": 5, "nodes": [{ "commit": { "statusCheckRollup": { "contexts": {
            "checkRunCountsByState": [
                { "state": "SUCCESS", "count": 8 },
                { "state": "SKIPPED", "count": 2 },
                { "state": "FAILURE", "count": 1 },
            ],
            "statusContextCountsByState": [{ "state": "PENDING", "count": 1 }],
        }}}}]},
    })
}

fn repository() -> Repository {
    Reference::parse("https://github.com/loja/api/pull/1")
        .unwrap()
        .repository
}

fn read(node: &Value) -> PullRequest {
    PullRequest::read(&repository(), node).unwrap()
}

#[test]
fn reads_the_summary() {
    let pull_request = read(&node());
    assert_eq!(
        pull_request.checks,
        Checks {
            passed: 10,
            failed: 1,
            running: 1
        }
    );
    assert_eq!(pull_request.open_threads, 1);
    assert_eq!(pull_request.commits, 5);
    assert_eq!(
        pull_request.reference.url(),
        "https://github.com/loja/api/pull/61"
    );
}

#[test]
fn a_pull_request_without_checks_or_author_is_read() {
    let mut node = node();
    node["author"] = Value::Null;
    node["commits"]["nodes"][0]["commit"]["statusCheckRollup"] = Value::Null;
    let pull_request = read(&node);
    assert_eq!(pull_request.checks.total(), 0);
    assert_eq!(pull_request.author, UNKNOWN_AUTHOR);
}

#[test]
fn tells_the_first_thing_in_the_way() {
    let mut pull_request = read(&node());
    assert_eq!(
        pull_request.situation().label(),
        "CI falhou em 1 de 12 checks"
    );
    pull_request.conflict = true;
    assert_eq!(pull_request.situation(), Situation::Conflict);
    pull_request.draft = true;
    assert_eq!(pull_request.situation().label(), "Rascunho · CI falhou");
    assert!(!pull_request.situation().needs_author());
    pull_request.draft = false;
    pull_request.conflict = false;
    pull_request.checks.failed = 0;
    assert_eq!(pull_request.situation().label(), "CI rodando · 10 de 11");
    pull_request.checks.running = 0;
    assert_eq!(
        pull_request.situation().label(),
        "1 comentário sem resolver"
    );
    pull_request.open_threads = 0;
    assert_eq!(pull_request.situation(), Situation::AwaitingReview);
    pull_request.review = ReviewDecision::ChangesRequested;
    assert!(pull_request.situation().needs_author());
    pull_request.review = ReviewDecision::NotNeeded;
    assert_eq!(pull_request.situation(), Situation::Ready);
    pull_request.lifecycle = Lifecycle::Merged;
    assert_eq!(pull_request.situation(), Situation::Merged);
}

#[test]
fn reads_the_detail_with_what_is_pending_first() {
    let mut node = node();
    let at = |hour: u32| format!("2026-12-27T{hour:02}:00:00Z");
    node["body"] = json!("Descrição");
    node["comments"] = json!({ "nodes": [
        { "author": { "login": "ana" }, "body": "primeiro", "createdAt": at(1), "isMinimized": false },
        { "author": { "login": "bot" }, "body": "escondido", "createdAt": at(2), "isMinimized": true },
    ]});
    node["reviews"] = json!({ "nodes": [
        { "author": { "login": "bia" }, "body": "", "state": "COMMENTED", "submittedAt": at(3) },
        { "author": { "login": "bia" }, "body": "", "state": "APPROVED", "submittedAt": at(4) },
        { "author": { "login": "bia" }, "body": "x", "state": "PENDING", "submittedAt": null },
    ]});
    node["threads"] = json!({ "nodes": [
        { "isResolved": true, "isOutdated": false, "path": "a.ts", "line": 1, "comments": { "nodes": [] } },
        { "isResolved": false, "isOutdated": true, "path": "b.ts", "line": null, "originalLine": 7,
          "comments": { "totalCount": 1, "nodes": [{ "author": null, "body": "aqui", "createdAt": at(5) }] } },
    ]});
    node["files"] = json!({ "nodes": [{ "path": "a.ts", "additions": 3, "deletions": 1 }] });
    node["head"] = json!({ "nodes": [{ "commit": { "statusCheckRollup": { "contexts": { "nodes": [
        { "__typename": "CheckRun", "name": "testes", "status": "COMPLETED", "conclusion": "SUCCESS",
          "detailsUrl": "https://github.com/x", "checkSuite": { "workflowRun": { "workflow": { "name": "CI" } } } },
        { "__typename": "CheckRun", "name": "build", "status": "IN_PROGRESS", "conclusion": null, "checkSuite": { "workflowRun": null } },
        { "__typename": "StatusContext", "context": "deploy", "state": "ERROR", "targetUrl": "javascript:alert(1)" },
    ]}}}}]});

    let detail = Detail::read(&repository(), &node).unwrap();
    let places: Vec<String> = detail.threads.iter().map(Thread::place).collect();
    assert_eq!(places, ["b.ts:7", "a.ts:1"]);
    let comments: Vec<(&str, Option<Conclusion>)> = detail
        .comments
        .iter()
        .map(|comment| (comment.author.as_str(), comment.conclusion))
        .collect();
    assert_eq!(
        comments,
        [("bia", Some(Conclusion::Approved)), ("ana", None)]
    );
    let checks: Vec<(&str, CheckOutcome, bool)> = detail
        .checks
        .iter()
        .map(|check| (check.name.as_str(), check.outcome, check.url.is_some()))
        .collect();
    assert_eq!(
        checks,
        [
            ("deploy", CheckOutcome::Failed, false),
            ("build", CheckOutcome::Running, false),
            ("testes", CheckOutcome::Passed, true),
        ]
    );
    assert_eq!(detail.checks[2].workflow.as_deref(), Some("CI"));
}
