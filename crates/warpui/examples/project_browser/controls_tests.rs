use super::*;

#[test]
fn navigation_controls_probe_accepts_only_explicit_http_loopback_fixtures() {
    for url in [
        "http://127.0.0.1:8123/project",
        "http://[::1]:8123/project",
        "http://localhost:8123/project",
    ] {
        assert!(fixture_url(url).is_ok(), "{url}");
    }
    for url in [
        "https://127.0.0.1/project",
        "http://example.com/project",
        "http://127.0.0.1.example.com/project",
        "about:blank",
        "file:///C:/Windows",
        "/relative",
    ] {
        assert!(fixture_url(url).is_err(), "{url}");
    }
}
