use proptest::prelude::*;

use super::*;

#[test]
fn resolves_development_hosts_and_public_addresses() {
    for (input, expected) in [
        (" localhost:3000/test ", "http://localhost:3000/test"),
        ("localhost:443/test", "http://localhost:443/test"),
        ("127.0.0.1:5173", "http://127.0.0.1:5173/"),
        ("[::1]:8080", "http://[::1]:8080/"),
        ("app.localhost:9000", "http://app.localhost:9000/"),
        ("example.com/path", "https://example.com/path"),
        ("https://localhost:3000", "https://localhost:3000/"),
        ("about:blank", "about:blank"),
    ] {
        assert_eq!(address(input, "ddg").unwrap().as_str(), expected);
    }
    assert!(address(" \n\t", "google").is_none());
}

#[test]
fn searches_text_and_unsupported_schemes_without_executing_them() {
    for input in [
        "javascript:alert(1)",
        "file:///C:/Windows",
        "ms-settings:display",
        "data:text/html,hi",
        "C:\\Windows\\System32",
        "pão + café",
        "example.com:invalid",
    ] {
        let resolved = address(input, "google").unwrap();
        assert_eq!(resolved.host_str(), Some("www.google.com"));
        assert_eq!(
            resolved
                .query_pairs()
                .find(|(key, _)| key == "q")
                .unwrap()
                .1,
            input
        );
    }
    assert_eq!(
        address("search words", "unknown").unwrap().host_str(),
        Some("duckduckgo.com")
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn all_resolved_addresses_satisfy_the_model_policy(input in ".{0,256}") {
        if let Some(url) = address(&input, "ddg") {
            prop_assert!(parse_url(url.as_str()).is_ok());
        } else {
            prop_assert!(input.trim().is_empty());
        }
    }
}
