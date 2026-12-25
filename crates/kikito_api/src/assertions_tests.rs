use super::*;

fn response(status: u16, body: &str) -> ApiResponse {
    ApiResponse {
        status,
        reason: String::new(),
        http_version: "HTTP/1.1".to_owned(),
        headers: vec![(
            "content-type".to_owned(),
            "application/json; charset=utf-8".to_owned(),
        )],
        body: body.as_bytes().to_vec(),
        truncated: false,
        elapsed_ms: 84,
        final_url: String::new(),
        redirects: Vec::new(),
    }
}

fn passed(script: &str, response: &ApiResponse) -> Vec<bool> {
    evaluate(script, response)
        .into_iter()
        .map(|result| result.passed)
        .collect()
}

#[test]
fn status_assertions() {
    let ok = response(201, "{}");
    assert_eq!(
        passed(
            "status == 201\nstatus < 300\nstatus 2xx\nstatus != 201\nstatus 4xx",
            &ok
        ),
        vec![true, true, true, false, false]
    );
}

#[test]
fn comments_and_blank_lines_are_skipped() {
    let ok = response(200, "{}");
    assert_eq!(evaluate("# título\n\n// nada\nstatus == 200", &ok).len(), 1);
}

#[test]
fn time_body_and_header_assertions() {
    let ok = response(200, "{\"id\":\"ord_1\"}");
    assert_eq!(
        passed(
            "time < 500\ntime < 50ms\nbody contains \"ord_\"\nbody contains \"x\"\nheader content-type contains \"json\"\nheader x-id exists",
            &ok
        ),
        vec![true, false, true, false, true, false]
    );
}

#[test]
fn json_assertions() {
    let ok = response(
        200,
        "{\"id\":\"ord_8f2k1c\",\"status\":\"shipped\",\"total\":9980,\"items\":[{\"qty\":2}]}",
    );
    assert_eq!(
        passed(
            "json $.id exists\njson $.missing exists\njson $.status == \"shipped\"\njson $.status == shipped\njson $.total > 0\njson $.items[0].qty == 2\njson $.total != 1",
            &ok
        ),
        vec![true, false, true, true, true, true, true]
    );
}

#[test]
fn failures_explain_what_was_received() {
    let failed = evaluate("status == 204", &response(409, "{}"));
    assert_eq!(
        failed[0].detail.as_deref(),
        Some("esperado == 204, recebido 409")
    );
}

#[test]
fn unknown_lines_fail_with_a_hint() {
    let results = evaluate("expect(response).ok\nstatus ~ 2", &response(200, "{}"));
    assert!(results.iter().all(|result| !result.passed));
    assert!(
        results[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("não entendi")
    );
    assert!(results[1].detail.as_deref().unwrap().contains("operador"));
}

#[test]
fn json_assertion_on_non_json_body_fails() {
    let mut html = response(200, "<html>");
    html.headers.clear();
    assert_eq!(passed("json $.id exists", &html), vec![false]);
}
