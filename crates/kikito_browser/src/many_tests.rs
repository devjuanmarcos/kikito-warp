use std::time::Duration;

use super::*;

fn text(contents: &[Content]) -> Value {
    serde_json::from_str(&tools::texts(contents)).unwrap()
}

#[test]
fn items_run_side_by_side_and_answer_in_order() {
    let running = AtomicUsize::new(0);
    let most = AtomicUsize::new(0);
    let items: Vec<usize> = (0..12).collect();
    let doubled = each(&items, 4, |item| {
        most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(20));
        running.fetch_sub(1, Ordering::SeqCst);
        item * 2
    });
    assert_eq!(doubled, (0..12).map(|item| item * 2).collect::<Vec<_>>());
    assert!((2..=4).contains(&most.load(Ordering::SeqCst)));
}

#[test]
fn the_report_says_what_failed_and_where() {
    let passed = Outcome {
        values: vec!["3".to_owned()],
        failure: None,
        console: Some((2, "x".repeat(900))),
    };
    let failed = Outcome {
        values: Vec::new(),
        failure: Some(("2 browser_wait".to_owned(), "não apareceu".to_owned())),
        console: None,
    };
    let report = text(&report(&["a", "b"], &[passed, failed], 1.26).unwrap());
    assert_eq!(report["passed"], 1);
    assert_eq!(report["seconds"], 1.3);
    assert_eq!(
        report["failed"],
        json!([{ "url": "b", "step": "2 browser_wait", "error": "não apareceu" }])
    );
    assert_eq!(report["values"], json!([{ "url": "a", "values": ["3"] }]));
    assert_eq!(report["console_errors"][0]["errors"], 2);
    assert!(report.to_string().len() < 600);
}

#[test]
fn wrong_requests_fail_before_opening_anything() {
    let run = |arguments: Value| {
        let steps = arguments["steps"].as_array().cloned().unwrap_or_default();
        super::run(&arguments, arguments["urls"].as_array().unwrap(), &steps)
            .map(|contents| text(&contents))
            .unwrap_err()
    };
    assert!(run(json!({ "urls": [] })).contains("1 a 200"));
    assert!(run(json!({ "urls": [3] })).contains("em texto"));
    assert!(run(json!({ "urls": ["a"], "target_id": "x" })).contains("não os dois"));
    let screenshot = json!({ "urls": ["a"], "steps": [{ "tool": "browser_screenshot" }] });
    assert!(run(screenshot).contains("browser_eval"));
    let elsewhere = json!({ "urls": ["a"], "steps": [
        { "tool": "browser_click", "arguments": { "target_id": "x", "ref": 1 } },
    ]});
    assert!(run(elsewhere).contains("target_id"));
}
