use chrono::TimeZone as _;

use super::*;

fn log(name: &str) -> ServiceLog {
    ServiceLog::new(
        1_u64.into(),
        Service {
            name: name.to_owned(),
            ..Service::default()
        },
    )
}

fn at(second: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 12, 25, 14, 2, second).unwrap()
}

fn texts(log: &ServiceLog) -> Vec<&str> {
    log.lines.iter().map(|line| line.text.as_str()).collect()
}

#[test]
fn joins_services_by_the_time_of_each_line() {
    let mut database = log("Banco");
    let mut api = log("API");
    database.write(at(1), "ready");
    api.write(at(3), "listening");
    database.write(at(5), "query");
    api.write(at(5), "GET /");
    assert_eq!(
        joined_text(&[&database, &api], 3),
        "14:02:03 API | listening\n14:02:05 Banco | query\n14:02:05 API | GET /"
    );
}

#[test]
fn a_replayed_container_line_goes_to_its_own_time() {
    let mut database = log("Banco");
    let raw = |second, text: &str| format!("{} {text}", at(second).to_rfc3339());
    database.note(at(4), "caiu");
    database.write_from_container("db-1", None, &raw(2, "starting"), at(9));
    database.write_from_container("db-1", Some("cache"), &raw(6, "ready"), at(9));
    assert_eq!(texts(&database), ["starting", "caiu", "cache: ready"]);
    assert!(database.has_container_lines());

    database.forget_container("db-1");
    assert_eq!(texts(&database), ["caiu"]);
    assert!(!database.has_container_lines());
}

#[test]
fn a_container_line_without_time_uses_now() {
    let mut database = log("Banco");
    database.write_from_container("db-1", None, "sem horário aqui", at(9));
    assert_eq!(database.lines[0].at, at(9));
    assert_eq!(texts(&database), ["sem horário aqui"]);
}

#[test]
fn drops_colors_blank_lines_and_earlier_versions_of_a_line() {
    let mut api = log("API");
    api.write(at(1), "\x1b[32mpronto\x1b[0m\r");
    api.write(at(1), "   ");
    api.write(at(1), "\x1b[0m");
    api.write(at(2), "10%\r50%\r100%");
    assert_eq!(texts(&api), ["pronto", "100%"]);
}

#[test]
fn keeps_only_the_newest_lines_of_each_service() {
    let mut api = log("API");
    for number in 0..KEPT_LINES + 2 {
        api.write(at(1), &number.to_string());
    }
    assert_eq!(api.lines.len(), KEPT_LINES);
    assert_eq!(api.lines[0].text, "2");
}
