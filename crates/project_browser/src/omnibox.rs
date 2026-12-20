//! Address entry and search, adapted from RustChrome's MIT-licensed rc-core.
//! See third_party/RustChrome/LICENSE and REUSE.md for provenance.

use url::{Host, Url};

use crate::parse_url;

pub const SEARCH_ENGINES: &[(&str, &str, &str)] = &[
    ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q={q}"),
    ("google", "Google", "https://www.google.com/search?q={q}"),
    ("bing", "Bing", "https://www.bing.com/search?q={q}"),
    (
        "brave",
        "Brave Search",
        "https://search.brave.com/search?q={q}",
    ),
    (
        "startpage",
        "Startpage",
        "https://www.startpage.com/sp/search?query={q}",
    ),
];

fn search_template(id: &str) -> &'static str {
    SEARCH_ENGINES
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.2)
        .unwrap_or(SEARCH_ENGINES[0].2)
}

fn encode_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for byte in query.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Resolves human address-bar input. Blank input leaves the current page unchanged.
/// This is not a replacement for strict URL validation on automation commands.
pub fn address(input: &str, engine: &str) -> Option<Url> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if let Ok(url) = parse_url(input) {
        return Some(url);
    }
    if !input.chars().any(char::is_whitespace)
        && !input.contains(['@', '\\'])
        && let Ok(candidate) = Url::parse(&format!("https://{input}"))
    {
        let host = candidate.host();
        let local = match host {
            Some(Host::Domain(domain)) => domain == "localhost" || domain.ends_with(".localhost"),
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        };
        let address = local
            || match host {
                Some(Host::Domain(domain)) => domain.contains('.'),
                Some(Host::Ipv4(_) | Host::Ipv6(_)) => true,
                None => false,
            };
        if address {
            if local {
                return Url::parse(&format!("http://{input}")).ok();
            }
            return Some(candidate);
        }
    }
    Url::parse(&search_template(engine).replace("{q}", &encode_query(input))).ok()
}

#[cfg(test)]
#[path = "omnibox_tests.rs"]
mod tests;
