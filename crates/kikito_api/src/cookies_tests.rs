use super::*;

const NOW: i64 = 1_800_000_000;

fn url(text: &str) -> Url {
    Url::parse(text).unwrap()
}

/// The `Cookie` header for `to` after `from` answered with `headers`.
fn header(from: &str, headers: &[&str], to: &str) -> Option<String> {
    let mut jar = CookieJar::default();
    for header in headers {
        jar.receive(header, &url(from), NOW);
    }
    jar.header_for(&url(to), NOW)
}

#[test]
fn a_cookie_goes_back_to_its_own_host_only() {
    let set = ["sid=abc; Path=/"];
    let from = "https://api.loja.com/login";
    assert_eq!(
        header(from, &set, "https://api.loja.com/x").unwrap(),
        "sid=abc"
    );
    assert_eq!(
        header(from, &set, "https://api.loja.com:8443/x").unwrap(),
        "sid=abc"
    );
    assert_eq!(header(from, &set, "https://loja.com/x"), None);
    assert_eq!(header(from, &set, "https://v2.api.loja.com/x"), None);
    assert_eq!(header(from, &set, "https://outra-api.loja.com/x"), None);
}

#[test]
fn a_domain_reaches_the_subdomains_but_not_other_sites() {
    let from = "https://api.loja.com.br/login";
    let set = ["sid=abc; Path=/; Domain=.loja.com.br"];
    assert!(header(from, &set, "https://www.loja.com.br/").is_some());
    assert!(header(from, &set, "https://loja.com.br/").is_some());
    assert_eq!(header(from, &set, "https://minhaloja.com.br/"), None);
    for domain in ["com.br", "outra.com.br", "www.loja.com.br"] {
        let set = format!("sid=abc; Path=/; Domain={domain}");
        assert_eq!(header(from, &[&set], "https://www.loja.com.br/"), None);
        assert_eq!(header(from, &[&set], from), None);
    }
}

#[test]
fn addresses_have_no_subdomains() {
    let from = "http://127.0.0.1:3000/";
    assert!(header(from, &["a=1; Domain=127.0.0.1"], "http://127.0.0.1:4000/").is_some());
    assert_eq!(header(from, &["a=1; Domain=0.0.1"], from), None);
    assert!(
        header(
            "http://localhost/",
            &["a=1; Domain=localhost"],
            "http://localhost/"
        )
        .is_some()
    );
}

#[test]
fn the_path_limits_where_a_cookie_goes() {
    let from = "https://loja.com/conta/login";
    assert!(header(from, &["a=1"], "https://loja.com/conta/perfil").is_some());
    assert!(header(from, &["a=1"], "https://loja.com/conta").is_some());
    assert_eq!(header(from, &["a=1"], "https://loja.com/contas"), None);
    assert_eq!(header(from, &["a=1"], "https://loja.com/"), None);
    assert_eq!(
        header(from, &["a=1; Path=/", "b=2"], "https://loja.com/conta/x").unwrap(),
        "b=2; a=1"
    );
}

#[test]
fn a_secure_cookie_needs_https_both_ways() {
    let set = ["sid=abc; Path=/; Secure"];
    assert!(header("https://loja.com/", &set, "wss://loja.com/tempo-real").is_some());
    assert_eq!(header("https://loja.com/", &set, "http://loja.com/"), None);
    assert_eq!(header("http://loja.com/", &set, "https://loja.com/"), None);

    let mut jar = CookieJar::default();
    jar.receive(set[0], &url("https://loja.com/"), NOW);
    jar.receive("sid=forjado; Path=/", &url("http://loja.com/"), NOW);
    assert_eq!(
        jar.header_for(&url("https://loja.com/"), NOW).unwrap(),
        "sid=abc"
    );
}

#[test]
fn prefixed_names_keep_their_promises() {
    let site = "https://loja.com/";
    for refused in [
        "__Secure-a=1; Path=/",
        "__Host-a=1; Secure",
        "__Host-a=1; Secure; Path=/; Domain=loja.com",
    ] {
        assert_eq!(header(site, &[refused], site), None, "{refused}");
    }
    assert!(header(site, &["__Host-a=1; Secure; Path=/"], site).is_some());
}

#[test]
fn cookies_end_when_the_server_says() {
    let site = "https://loja.com/";
    let mut jar = CookieJar::default();
    jar.receive(
        "a=1; Max-Age=60; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        &url(site),
        NOW,
    );
    assert!(jar.header_for(&url(site), NOW + 59).is_some());
    assert_eq!(jar.header_for(&url(site), NOW + 60), None);

    jar.receive("a=; Max-Age=0", &url(site), NOW);
    assert!(jar.is_empty());
    jar.receive("b=2", &url(site), NOW);
    jar.receive("b=; Expires=Thu, 01 Jan 1970 00:00:00 GMT", &url(site), NOW);
    assert!(jar.is_empty());
}

#[test]
fn dates_come_in_many_forms() {
    for text in [
        "Sun, 06 Nov 1994 08:49:37 GMT",
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
    ] {
        assert_eq!(parse_date(text), Some(784_111_777), "{text}");
    }
    assert_eq!(
        parse_date("Thu, 29 Feb 2024 00:00:00 GMT"),
        Some(1_709_164_800)
    );
    assert_eq!(parse_date("amanhã"), None);
}

#[test]
fn a_value_is_replaced_removed_and_never_printed() {
    let site = url("https://loja.com/");
    let mut jar = CookieJar::default();
    jar.receive("sid=primeiro-valor", &site, NOW);
    jar.receive("sid=segundo-valor", &site, NOW);
    assert_eq!(jar.header_for(&site, NOW).unwrap(), "sid=segundo-valor");
    assert!(!format!("{jar:?}").contains("segundo-valor"));
    let key = jar.alive(NOW).next().unwrap().key();
    jar.remove(&key);
    assert!(jar.is_empty());
    jar.receive("a=1\r\nX: y", &site, NOW);
    assert!(jar.is_empty());
}
