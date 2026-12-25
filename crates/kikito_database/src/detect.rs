//! Finds database addresses in the `.env` files of a project.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_yaml::Value;
use url::Url;

use crate::connection::{Connection, Engine, Secret, Tls, is_local_host};

const FILES: &[&str] = &[
    ".env",
    ".env.local",
    ".env.development",
    ".env.development.local",
    ".env.dev",
    ".env.test",
    ".env.staging",
    ".env.prod",
    ".env.production",
    ".env.production.local",
];
const COMPOSE_FILES: &[&str] = &[
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_EXPANSIONS: usize = 5;

/// Prefixes of addresses split in several variables, with the engine when the prefix tells it.
const PREFIXES: &[(&str, Option<Engine>)] = &[
    ("DB_", None),
    ("DATABASE_", None),
    ("TYPEORM_", None),
    ("PG", Some(Engine::Postgres)),
    ("PG_", Some(Engine::Postgres)),
    ("POSTGRES_", Some(Engine::Postgres)),
    ("POSTGRESQL_", Some(Engine::Postgres)),
    ("MYSQL_", Some(Engine::MySql)),
    ("MARIADB_", Some(Engine::MySql)),
];

type Variables = HashMap<String, String>;

struct Address {
    variable: String,
    engine: Engine,
    host: String,
    port: Option<u16>,
    user: String,
    password: String,
    database: String,
    ssl: Option<String>,
}

/// The connections of `project`, in the order of its folders and files.
pub fn detect(project: &Path) -> Vec<Connection> {
    let mut found: Vec<Connection> = Vec::new();
    for folder in kikito_environments::project_folders(project) {
        for file in FILES {
            let path = folder.join(file);
            let Some(text) = read_small(&path) else {
                continue;
            };
            let entries = parse(&text);
            let variables: Variables = entries.iter().cloned().collect();
            for mut address in addresses(&entries, &variables) {
                publish_container(project, &folder, &variables, &mut address);
                let connection = connection(relative(project, &path), address);
                let known = found.iter().any(|known| same_database(known, &connection));
                if !known {
                    found.push(connection);
                }
            }
        }
    }
    found
}

fn read_small(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn relative(project: &Path, path: &Path) -> String {
    path.strip_prefix(project)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn same_database(a: &Connection, b: &Connection) -> bool {
    a.engine == b.engine
        && a.host == b.host
        && a.port == b.port
        && a.user == b.user
        && a.database == b.database
        && a.password == b.password
        && a.tls == b.tls
        && a.may_be_production() == b.may_be_production()
}

fn connection(file: String, address: Address) -> Connection {
    let tls = tls(&address.host, address.ssl.as_deref());
    Connection {
        file,
        variable: address.variable,
        engine: address.engine,
        port: address.port.unwrap_or(address.engine.default_port()),
        host: address.host,
        user: address.user,
        database: address.database,
        password: Secret::new(address.password),
        tls,
    }
}

/// Outside this computer the password only travels encrypted, unless the file says otherwise.
fn tls(host: &str, mode: Option<&str>) -> Tls {
    let mode = mode.unwrap_or_default().to_ascii_lowercase();
    match mode.as_str() {
        "disable" | "disabled" | "false" | "0" | "no" | "off" => Tls::Off,
        "" | "allow" | "prefer" | "preferred" => {
            if is_local_host(host) {
                Tls::Off
            } else {
                Tls::Verified
            }
        }
        _ => Tls::Verified,
    }
}

/// The variables of a `.env` file in order, already expanded. Those that depend on something the
/// file does not define are left out.
fn parse(text: &str) -> Vec<(String, String)> {
    let mut raw: Vec<(String, String, bool)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        if line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        if valid {
            let (value, expands) = unquote(value.trim());
            raw.push((name.to_owned(), value, expands));
        }
    }
    let known: Variables = raw
        .iter()
        .map(|(name, value, _)| (name.clone(), value.clone()))
        .collect();
    raw.into_iter()
        .filter_map(|(name, value, expands)| {
            let value = if expands {
                expand(&value, &known, MAX_EXPANSIONS)?
            } else {
                value
            };
            Some((name, value))
        })
        .collect()
}

/// The value and whether `${...}` inside it means another variable.
fn unquote(value: &str) -> (String, bool) {
    for quote in ['"', '\'', '`'] {
        if let Some(rest) = value.strip_prefix(quote)
            && let Some(end) = rest.find(quote)
        {
            return (rest[..end].to_owned(), quote != '\'');
        }
    }
    let end = value.find(" #").unwrap_or(value.len());
    (value[..end].trim_end().to_owned(), true)
}

/// Replaces `${NAME}` and `${NAME:-default}`.
fn expand(value: &str, known: &Variables, depth: usize) -> Option<String> {
    let mut output = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        output.push_str(&rest[..start]);
        let inside = &rest[start + 2..];
        let end = inside.find('}')?;
        let (name, default) = match inside[..end].split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (&inside[..end], None),
        };
        let replacement = match known.get(name).filter(|value| !value.is_empty()) {
            Some(value) => expand(value, known, depth.checked_sub(1)?)?,
            None => default?.to_owned(),
        };
        output.push_str(&replacement);
        rest = &inside[end + 1..];
    }
    output.push_str(rest);
    Some(output)
}

fn addresses(entries: &[(String, String)], variables: &Variables) -> Vec<Address> {
    let from_urls = entries
        .iter()
        .filter_map(|(name, value)| from_url(name, value));
    let from_parts = PREFIXES
        .iter()
        .filter_map(|(prefix, engine)| from_parts(prefix, *engine, variables));
    from_urls.chain(from_parts).collect()
}

fn engine_from(name: &str) -> Option<Engine> {
    let name = name.to_ascii_lowercase();
    if name.contains("postgres") || name.starts_with("pg") || name.contains("psycopg") {
        Some(Engine::Postgres)
    } else if name.contains("mysql") || name.contains("mariadb") {
        Some(Engine::MySql)
    } else {
        None
    }
}

/// Every part is read here and handed over one by one, so nothing else in the address, such as a
/// second host or a socket, reaches the driver.
fn from_url(variable: &str, value: &str) -> Option<Address> {
    let (scheme, _) = value.split_once("://")?;
    let engine = match scheme.split('+').next()? {
        "postgres" | "postgresql" => Engine::Postgres,
        "mysql" | "mysql2" | "mariadb" => Engine::MySql,
        _ => return None,
    };
    let url = Url::parse(value).ok()?;
    let host = percent_decode(url.host_str()?)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if !is_host(host) {
        return None;
    }
    let mut ssl = None;
    for (name, value) in url.query_pairs() {
        match name.to_ascii_lowercase().as_str() {
            "host" | "hostaddr" | "port" | "socket" | "service" => return None,
            "sslmode" | "ssl-mode" | "ssl" | "tls" => ssl = Some(value.into_owned()),
            _ => {}
        }
    }
    Some(Address {
        variable: variable.to_owned(),
        engine,
        host: host.to_owned(),
        port: url.port(),
        user: percent_decode(url.username())?,
        password: percent_decode(url.password().unwrap_or_default())?,
        database: percent_decode(url.path().trim_matches('/'))?,
        ssl,
    })
}

fn from_parts(prefix: &str, engine: Option<Engine>, variables: &Variables) -> Option<Address> {
    let find = |names: &[&str]| {
        names.iter().find_map(|name| {
            let name = format!("{prefix}{name}");
            let value = variables.get(&name).filter(|value| !value.is_empty())?;
            Some((name, value.clone()))
        })
    };
    let value = |names: &[&str]| find(names).map(|(_, value)| value);
    let (variable, host) = find(&["HOST", "HOSTNAME", "SERVER"])?;
    if !is_host(&host) {
        return None;
    }
    let port: Option<u16> = match value(&["PORT"]) {
        Some(port) => Some(port.parse().ok()?),
        None => None,
    };
    let kind = value(&[
        "CONNECTION",
        "TYPE",
        "DIALECT",
        "DRIVER",
        "ENGINE",
        "CLIENT",
    ]);
    let engine = match (engine, kind) {
        (Some(engine), _) => engine,
        (None, Some(kind)) => engine_from(&kind)?,
        (None, None) => match port {
            Some(5432) => Engine::Postgres,
            Some(3306) => Engine::MySql,
            _ => return None,
        },
    };
    Some(Address {
        variable,
        engine,
        host,
        port,
        user: value(&["USER", "USERNAME"])?,
        password: value(&["PASSWORD", "PASS", "PWD"]).unwrap_or_default(),
        database: value(&["NAME", "DATABASE", "DB", "DBNAME"]).unwrap_or_default(),
        ssl: value(&["SSLMODE", "SSL_MODE", "SSL"]),
    })
}

fn is_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'))
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let decoded = (byte == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|digits| hex::decode(digits).ok());
        match decoded {
            Some(decoded) => {
                bytes.extend(decoded);
                rest = &after[2..];
            }
            None => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).ok()
}

/// A name that only exists inside Docker becomes the port the container publishes here.
fn publish_container(project: &Path, folder: &Path, variables: &Variables, address: &mut Address) {
    if address.host.eq_ignore_ascii_case("host.docker.internal") {
        address.host = "127.0.0.1".to_owned();
        return;
    }
    if address.host.contains(['.', ':']) || is_local_host(&address.host) {
        return;
    }
    let inside = address.port.unwrap_or(address.engine.default_port());
    let published = folder
        .ancestors()
        .take_while(|folder| folder.starts_with(project))
        .flat_map(|folder| COMPOSE_FILES.iter().map(move |file| folder.join(file)))
        .filter_map(|path| read_small(&path))
        .find_map(|text| published_port(&text, &address.host, inside, variables));
    if let Some(port) = published {
        address.host = "127.0.0.1".to_owned();
        address.port = Some(port);
    }
}

fn published_port(compose: &str, service: &str, inside: u16, variables: &Variables) -> Option<u16> {
    let compose: Value = serde_yaml::from_str(compose).ok()?;
    let services = compose.get("services")?.as_mapping()?;
    let (_, service) = services.iter().find(|(name, body)| {
        name.as_str() == Some(service)
            || body.get("container_name").and_then(Value::as_str) == Some(service)
    })?;
    service
        .get("ports")?
        .as_sequence()?
        .iter()
        .find_map(|port| {
            let (published, target) = port_pair(port, variables)?;
            (target == inside).then_some(published)
        })
}

/// `(published, target)` of `"5433:5432"`, `"127.0.0.1:5433:5432/tcp"` or the long form.
fn port_pair(port: &Value, variables: &Variables) -> Option<(u16, u16)> {
    let number = |value: &Value| match value.as_str() {
        Some(text) => expand(text, variables, MAX_EXPANSIONS)?.parse().ok(),
        None => value.as_u64().and_then(|number| u16::try_from(number).ok()),
    };
    if let Some(text) = port.as_str() {
        let text = expand(text, variables, MAX_EXPANSIONS)?;
        let text = text.split('/').next()?;
        let (rest, target) = text.rsplit_once(':')?;
        let published = rest.rsplit(':').next()?;
        return Some((published.parse().ok()?, target.parse().ok()?));
    }
    Some((
        number(port.get("published")?)?,
        number(port.get("target")?)?,
    ))
}

#[cfg(test)]
#[path = "detect_tests.rs"]
mod tests;
