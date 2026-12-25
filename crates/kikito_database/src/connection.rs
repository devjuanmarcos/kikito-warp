use std::fmt;
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Postgres,
    MySql,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Self::Postgres => "PostgreSQL",
            Self::MySql => "MySQL",
        }
    }

    pub(crate) fn default_port(self) -> u16 {
        match self {
            Self::Postgres => 5432,
            Self::MySql => 3306,
        }
    }
}

/// A password that never shows up in `Debug` output, so no log or panic can carry it.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Secret(String);

impl Secret {
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }

    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }

    /// `text` without the password. One or two characters would only garble the message.
    pub(crate) fn scrub(&self, text: &str) -> String {
        if self.0.chars().count() < 3 {
            return text.to_owned();
        }
        text.replace(&self.0, "***")
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tls {
    Off,
    /// Encrypted, with a certificate from a known authority.
    Verified,
}

/// A database address found in one of the project's files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    /// Relative to the project, with `/`.
    pub file: String,
    pub variable: String,
    pub engine: Engine,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub database: String,
    pub(crate) password: Secret,
    pub(crate) tls: Tls,
}

impl Connection {
    /// How people and agents name this connection.
    pub fn id(&self) -> String {
        format!("{}:{}", self.file, self.variable)
    }

    pub fn title(&self) -> &str {
        if self.database.is_empty() {
            &self.host
        } else {
            &self.database
        }
    }

    pub fn address(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    /// Whether the address is this computer. A tunnel to somewhere else also looks like this.
    pub fn is_local(&self) -> bool {
        is_local_host(&self.host)
    }

    /// Whether this may be a database other people depend on.
    pub fn may_be_production(&self) -> bool {
        let name = self.file.rsplit('/').next().unwrap_or_default();
        !self.is_local() || name.contains("prod") || name.contains("staging")
    }
}

pub(crate) fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
#[path = "connection_tests.rs"]
pub(crate) mod tests;
