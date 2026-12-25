//! Cookies kept between requests, one jar per environment, with the rules of RFC 6265.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// Jars by place, see `session::place`.
pub type CookieStore = BTreeMap<String, CookieJar>;

/// Browsers refuse longer ones too.
const MAX_COOKIE: usize = 4096;
/// The oldest goes when a jar is full.
const MAX_COOKIES: usize = 500;
/// Mark of a random value, unlike `portuguese` in a language cookie.
const LONG_VALUE: usize = 16;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    /// The server gave no domain, so subdomains do not get it.
    #[serde(default)]
    pub host_only: bool,
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
    /// Unix seconds; `None` lasts until the jar is cleared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
}

impl std::fmt::Debug for StoredCookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredCookie")
            .field("name", &self.name)
            .field("domain", &self.domain)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// What tells a cookie from the others of a jar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookieKey {
    pub name: String,
    pub domain: String,
    pub path: String,
}

impl StoredCookie {
    pub fn key(&self) -> CookieKey {
        CookieKey {
            name: self.name.clone(),
            domain: self.domain.clone(),
            path: self.path.clone(),
        }
    }

    fn is_alive(&self, now: i64) -> bool {
        self.expires.is_none_or(|expires| expires > now)
    }

    fn goes_to(&self, url: &Url) -> bool {
        let Some(host) = host_of(url) else {
            return false;
        };
        let same_place = if self.host_only {
            host == self.domain
        } else {
            domain_matches(&host, &self.domain)
        };
        same_place && path_matches(url.path(), &self.path) && (!self.secure || is_secure(url))
    }

    /// Whether the value may identify the user, and so must be masked wherever it shows up.
    pub fn is_sensitive(&self) -> bool {
        self.http_only
            || self.value.len() >= LONG_VALUE
            || self.value.bytes().any(|byte| byte.is_ascii_digit())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CookieJar {
    /// Oldest first.
    cookies: Vec<StoredCookie>,
}

impl CookieJar {
    pub fn alive(&self, now: i64) -> impl Iterator<Item = &StoredCookie> {
        self.cookies
            .iter()
            .filter(move |cookie| cookie.is_alive(now))
    }

    pub fn is_empty(&self) -> bool {
        self.cookies.is_empty()
    }

    /// Cookies a request to `url` carries, in the order they go.
    pub fn sent_to(&self, url: &Url, now: i64) -> Vec<&StoredCookie> {
        let mut cookies: Vec<&StoredCookie> = self
            .alive(now)
            .filter(|cookie| cookie.goes_to(url))
            .collect();
        cookies.sort_by_key(|cookie| std::cmp::Reverse(cookie.path.len()));
        cookies
    }

    /// Value of the `Cookie` header for `url`.
    pub fn header_for(&self, url: &Url, now: i64) -> Option<String> {
        let pairs: Vec<String> = self
            .sent_to(url, now)
            .iter()
            .map(|cookie| format!("{}={}", cookie.name, cookie.value))
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }

    /// Follows a `Set-Cookie` header received from `url`, unless `url` may not set that cookie.
    pub fn receive(&mut self, header: &str, url: &Url, now: i64) {
        self.cookies.retain(|cookie| cookie.is_alive(now));
        let Some(cookie) = parse(header, url, now) else {
            return;
        };
        // Someone on the network could answer for the http address and change the https session.
        let hides_secure = !is_secure(url)
            && self.cookies.iter().any(|known| {
                known.secure
                    && known.name == cookie.name
                    && (domain_matches(&known.domain, &cookie.domain)
                        || domain_matches(&cookie.domain, &known.domain))
                    && path_matches(&cookie.path, &known.path)
            });
        if hides_secure {
            return;
        }
        let known = self
            .cookies
            .iter()
            .position(|known| known.key() == cookie.key() && known.host_only == cookie.host_only);
        match (known, cookie.is_alive(now)) {
            (Some(index), true) => self.cookies[index] = cookie,
            (Some(index), false) => {
                self.cookies.remove(index);
            }
            (None, true) => {
                if self.cookies.len() >= MAX_COOKIES {
                    self.cookies.remove(0);
                }
                self.cookies.push(cookie);
            }
            (None, false) => {}
        }
    }

    pub fn remove(&mut self, key: &CookieKey) {
        self.cookies.retain(|cookie| cookie.key() != *key);
    }
}

fn is_secure(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "wss")
}

fn host_of(url: &Url) -> Option<String> {
    url.host_str()
        .map(|host| host.trim_end_matches('.').to_ascii_lowercase())
}

fn domain_matches(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|start| start.ends_with('.'))
            && host.parse::<std::net::IpAddr>().is_err()
}

fn path_matches(path: &str, cookie_path: &str) -> bool {
    path.strip_prefix(cookie_path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || cookie_path.ends_with('/'))
}

/// Where anyone can have a name, such as `com.br` or `github.io`.
fn is_public_suffix(domain: &str) -> bool {
    psl::suffix(domain.as_bytes()).is_some_and(|suffix| suffix.as_bytes() == domain.as_bytes())
}

fn default_path(url: &Url) -> String {
    match url.path().rfind('/') {
        None | Some(0) => "/".to_owned(),
        Some(end) => url.path()[..end].to_owned(),
    }
}

fn parse(header: &str, url: &Url, now: i64) -> Option<StoredCookie> {
    if header.chars().any(|c| c.is_control() && c != '\t') {
        return None;
    }
    let mut parts = header.split(';');
    let (name, value) = parts.next()?.split_once('=')?;
    let (name, value) = (name.trim(), value.trim());
    if name.is_empty() || name.len() + value.len() > MAX_COOKIE {
        return None;
    }
    let host = host_of(url)?;
    let mut cookie = StoredCookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: host.clone(),
        host_only: true,
        path: default_path(url),
        secure: false,
        http_only: false,
        expires: None,
    };
    let mut max_age = None;
    let mut wanted_domain = None;
    let mut has_root_path = false;
    for attribute in parts {
        let (key, value) = attribute.split_once('=').unwrap_or((attribute, ""));
        let value = value.trim();
        match key.trim().to_ascii_lowercase().as_str() {
            "domain" => {
                let domain = value
                    .strip_prefix('.')
                    .unwrap_or(value)
                    .to_ascii_lowercase();
                wanted_domain = Some(domain).filter(|domain| !domain.is_empty());
            }
            "path" => {
                has_root_path = value == "/";
                cookie.path = if value.starts_with('/') {
                    value.to_owned()
                } else {
                    default_path(url)
                };
            }
            "secure" => cookie.secure = true,
            "httponly" => cookie.http_only = true,
            "max-age" => {
                let digits = value.strip_prefix('-').unwrap_or(value);
                if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
                    let seconds = if value.starts_with('-') {
                        0
                    } else {
                        digits.parse().unwrap_or(i64::MAX)
                    };
                    max_age = Some(now.saturating_add(seconds));
                }
            }
            "expires" => cookie.expires = parse_date(value).or(cookie.expires),
            _ => {}
        }
    }
    cookie.expires = max_age.or(cookie.expires);
    let gave_domain = wanted_domain.is_some();
    if let Some(domain) = wanted_domain {
        let is_name = matches!(url.host(), Some(Host::Domain(_)));
        if domain != host && !(is_name && domain_matches(&host, &domain)) {
            return None;
        }
        if is_public_suffix(&domain) {
            if domain != host {
                return None;
            }
        } else {
            cookie.host_only = !is_name;
        }
        cookie.domain = domain;
    }
    let prefix = |prefix: &str| {
        name.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    };
    let is_refused = cookie.secure && !is_secure(url)
        || prefix("__Secure-") && !cookie.secure
        || prefix("__Host-") && (!cookie.secure || gave_domain || !has_root_path);
    (!is_refused).then_some(cookie)
}

/// Unix seconds of a cookie date, in any of the forms servers use (RFC 6265, section 5.1.1).
fn parse_date(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let (mut time, mut day, mut month, mut year) = (None, None, None, None);
    let is_separator = |c: char| !(c.is_ascii_alphanumeric() || c == ':');
    for token in text.split(is_separator).filter(|token| !token.is_empty()) {
        let digits = token.bytes().take_while(u8::is_ascii_digit).count();
        if time.is_none() && token.contains(':') {
            let parts: Vec<i64> = token
                .split(':')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            let [hour, minute, second] = parts[..] else {
                return None;
            };
            if !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second)
            {
                return None;
            }
            time = Some(hour * 3600 + minute * 60 + second);
        } else if day.is_none() && matches!(digits, 1 | 2) {
            day = token[..digits].parse::<i64>().ok();
        } else if month.is_none()
            && let Some(start) = token.get(..3)
            && let Some(index) = MONTHS
                .iter()
                .position(|month| start.eq_ignore_ascii_case(month))
        {
            month = Some(index as i64 + 1);
        } else if year.is_none() && matches!(digits, 2..=4) {
            year = token[..digits].parse::<i64>().ok().map(|year| match year {
                70..=99 => year + 1900,
                0..=69 => year + 2000,
                _ => year,
            });
        }
    }
    let (time, day, month, year) = (time?, day?, month?, year?);
    if !(1..=31).contains(&day) || year < 1601 {
        return None;
    }
    Some(days_since_epoch(year, month, day) * 86_400 + time)
}

/// Days from 1970-01-01, in the Gregorian calendar.
fn days_since_epoch(year: i64, month: i64, day: i64) -> i64 {
    // Counting years from March leaves the leap day at the end of them.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
#[path = "cookies_tests.rs"]
mod tests;
