//! Routes as frameworks write them (`/users/{id:int}`, `/users/:id`) turned into the addresses
//! the API tab uses, and compared with one another.

use crate::model::HttpMethod;

const BASE_URL: &str = "{{baseUrl}}";

/// `route` with every path parameter as a `{{variable}}`, and under `{{baseUrl}}` when it has no
/// address of its own.
pub fn to_url(route: &str) -> String {
    let route = route.trim();
    let (route, fragment) = match route.split_once('#') {
        Some((route, fragment)) => (route, format!("#{fragment}")),
        None => (route, String::new()),
    };
    let (address, query) = match route.split_once('?') {
        // `{id?}` is an optional parameter, not a query.
        Some((path, rest)) if !rest.starts_with('}') => (path, format!("?{rest}")),
        Some(_) | None => (route, String::new()),
    };
    let (origin, path) = split_origin(address);
    let origin = if origin.is_empty() { BASE_URL } else { origin };
    let path: Vec<String> = path.split('/').map(segment).collect();
    let path = path.join("/");
    let slash = if path.is_empty() || path.starts_with('/') {
        ""
    } else {
        "/"
    };
    format!("{origin}{slash}{path}{query}{fragment}")
}

/// Splits `{{baseUrl}}` or `https://host` from the path.
fn split_origin(address: &str) -> (&str, &str) {
    let start = if address.starts_with("{{") {
        address.find("}}").map_or(0, |end| end + 2)
    } else {
        address.find("://").map_or(0, |index| index + 3)
    };
    if start == 0 {
        return ("", address);
    }
    let end = address[start..]
        .find('/')
        .map_or(address.len(), |index| start + index);
    address.split_at(end)
}

fn segment(text: &str) -> String {
    if let Some(name) = text.strip_prefix(':').filter(|name| !name.is_empty()) {
        let end = name
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(name.len());
        let rest = name[end..].trim_start_matches('?');
        // `:id(\\d+)` limits what the parameter accepts.
        let rest = if rest.starts_with('(') { "" } else { rest };
        return format!("{}{rest}", variable(&name[..end]));
    }
    for (open, close) in [('<', '>'), ('[', ']')] {
        if let Some(name) = text
            .strip_prefix(open)
            .and_then(|text| text.strip_suffix(close))
        {
            let name = name.trim_matches(|c| c == open || c == close);
            // Flask writes the type first: `<int:id>`.
            return variable(name.rsplit(':').next().unwrap_or(name));
        }
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let (inner, end) = if let Some(double) = after.strip_prefix("{{") {
            match double.find("}}") {
                Some(end) => (&double[..end], end + 4),
                None => break,
            }
        } else {
            match closing_brace(after) {
                Some(end) => (&after[1..end], end + 1),
                None => break,
            }
        };
        // ASP.NET and Actix write the type or pattern last: `{id:int}`.
        out.push_str(&variable(inner.split([':', '=']).next().unwrap_or(inner)));
        rest = &after[end..];
    }
    out.push_str(if rest.len() == text.len() { text } else { rest });
    out
}

/// Where the first brace of `text` closes; a pattern may have braces of its own.
fn closing_brace(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (index, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn variable(name: &str) -> String {
    let name: String = name
        .trim()
        .trim_start_matches(['*', '.'])
        .trim_end_matches(['?', '*', '+'])
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{{{{{}}}}}", if name.is_empty() { "param" } else { &name })
}

/// What two requests to the same route have in common: the names of the path parameters, the
/// query and the local address do not count.
pub fn route_key(method: HttpMethod, url: &str) -> String {
    let url = to_url(url);
    let address = url.split(['?', '#']).next().unwrap_or_default();
    let (origin, path) = split_origin(address);
    let origin = origin.to_lowercase();
    let is_own = origin.replace('_', "") == "{{baseurl}}"
        || ["://localhost", "://127.0.0.1", "://[::1]", "://0.0.0.0"]
            .iter()
            .any(|local| origin.contains(local));
    let mut key = format!("{} ", method.as_str());
    if !is_own {
        key.push_str(&origin);
    }
    let mut rest = path.trim_end_matches('/');
    while let Some(start) = rest.find("{{") {
        key.push_str(&rest[..start].to_lowercase());
        key.push_str("{}");
        rest = rest[start..]
            .find("}}")
            .map_or("", |end| &rest[start + end + 2..]);
    }
    key.push_str(&rest.to_lowercase());
    key
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
