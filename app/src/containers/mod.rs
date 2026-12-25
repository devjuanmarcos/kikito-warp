//! Local Docker containers shown in the project's "Containers" panel: what the `docker` CLI
//! reports, how each container maps to a Kikito project and how the panel words it.

pub(crate) mod docker;
mod settings;

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, TimeZone};

use crate::local_workspace::model::ProjectId;

pub(crate) use settings::{ContainerLinks, ContainersSettings};

/// Log lines kept for the selected container; older lines scroll out.
pub(crate) const LOG_BUFFER_LINES: usize = 2000;

/// A followed log that ends sooner than this on a running container cannot be read right now, as
/// with the `none` log driver.
pub(crate) const LOG_QUICK_END: Duration = Duration::from_secs(2);

/// Wait before following a running container's logs again, after they ended right away
/// `quick_ends` times in a row.
pub(crate) fn log_retry_delay(quick_ends: u32) -> Duration {
    match quick_ends {
        0 => Duration::ZERO,
        1 => Duration::from_secs(10),
        2 => Duration::from_secs(30),
        3.. => Duration::from_secs(60),
    }
}

/// `docker ps` columns, tab separated, in the order [`parse_ps_line`] reads them.
pub(crate) const PS_FORMAT: &str = "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t\
{{.Ports}}\t{{.Label \"com.docker.compose.project\"}}\t\
{{.Label \"com.docker.compose.project.working_dir\"}}\t\
{{.Label \"com.docker.compose.service\"}}\t{{.Label \"kikito.project\"}}";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ContainerState {
    Created,
    Running,
    Paused,
    Restarting,
    Removing,
    Exited,
    Dead,
    Unknown,
}

impl ContainerState {
    pub(crate) fn parse(state: &str) -> Self {
        match state.trim().to_ascii_lowercase().as_str() {
            "created" => Self::Created,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "restarting" => Self::Restarting,
            "removing" => Self::Removing,
            "exited" => Self::Exited,
            "dead" => Self::Dead,
            _ => Self::Unknown,
        }
    }

    /// Whether the container holds resources and can be stopped.
    pub(crate) fn is_active(self) -> bool {
        match self {
            Self::Running | Self::Paused | Self::Restarting => true,
            Self::Created | Self::Removing | Self::Exited | Self::Dead | Self::Unknown => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContainerSummary {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: ContainerState,
    /// Docker's own English status, e.g. "Up 12 minutes (healthy)".
    pub status: String,
    pub ports: Vec<PublishedPort>,
    pub compose_project: Option<String>,
    pub compose_working_dir: Option<String>,
    pub compose_service: Option<String>,
    /// Value of the `kikito.project` label: a project name or id.
    pub kikito_project: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PublishedPort {
    pub host_ip: String,
    pub host_port: String,
    pub container_port: String,
    pub protocol: String,
}

impl PublishedPort {
    pub(crate) fn label(&self) -> String {
        format!(
            "{}:{} → {}/{}",
            display_host_ip(&self.host_ip),
            self.host_port,
            self.container_port,
            self.protocol
        )
    }

    pub(crate) fn local_address(&self) -> String {
        format!("{}:{}", display_host_ip(&self.host_ip), self.host_port)
    }
}

fn display_host_ip(ip: &str) -> &str {
    match ip {
        "" | "0.0.0.0" | "::" | "[::]" => "localhost",
        ip => ip,
    }
}

fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value != "<no value>").then(|| value.to_owned())
}

/// Reads one line of `docker ps --format` [`PS_FORMAT`].
pub(crate) fn parse_ps_line(line: &str) -> Option<ContainerSummary> {
    let line = line.trim_end_matches(['\r', '\n']);
    let columns: Vec<&str> = line.split('\t').collect();
    if columns.len() < 6 {
        return None;
    }
    let column = |index: usize| columns.get(index).copied().unwrap_or_default();
    let id = non_empty(column(0))?;
    let name = column(1).split(',').next().and_then(non_empty)?;
    Some(ContainerSummary {
        id,
        name,
        image: column(2).trim().to_owned(),
        state: ContainerState::parse(column(3)),
        status: column(4).trim().to_owned(),
        ports: parse_ports(column(5)),
        compose_project: non_empty(column(6)),
        compose_working_dir: non_empty(column(7)),
        compose_service: non_empty(column(8)),
        kikito_project: non_empty(column(9)),
    })
}

pub(crate) fn parse_ps_output(output: &str) -> Vec<ContainerSummary> {
    output.lines().filter_map(parse_ps_line).collect()
}

/// Published ports of a `docker ps` "Ports" column, without the IPv6 duplicates Docker lists for
/// every IPv4 binding. Exposed but unpublished ports ("5432/tcp") are left out.
pub(crate) fn parse_ports(ports: &str) -> Vec<PublishedPort> {
    let mut published: Vec<PublishedPort> = Vec::new();
    for entry in ports.split(',').map(str::trim) {
        let Some((host, container)) = entry.split_once("->") else {
            continue;
        };
        let Some((host_ip, host_port)) = host.rsplit_once(':') else {
            continue;
        };
        let (container_port, protocol) = container.split_once('/').unwrap_or((container, "tcp"));
        let port = PublishedPort {
            host_ip: host_ip.to_owned(),
            host_port: host_port.to_owned(),
            container_port: container_port.to_owned(),
            protocol: protocol.to_owned(),
        };
        let duplicate = published.iter().any(|known| {
            known.host_port == port.host_port
                && known.container_port == port.container_port
                && known.protocol == port.protocol
        });
        if !duplicate {
            published.push(port);
        }
    }
    published
}

/// Short port shown on the card, e.g. ":5432".
pub(crate) fn primary_port(container: &ContainerSummary) -> Option<String> {
    container
        .ports
        .first()
        .map(|port| format!(":{}", port.host_port))
}

/// Docker's English age ("12 minutes", "About an hour") in the panel's short pt-BR form.
fn short_age(age: &str) -> String {
    let age = age.trim();
    let lower = age.to_ascii_lowercase();
    match lower.as_str() {
        "less than a second" => return "menos de 1 s".to_owned(),
        "about a minute" => return "1 min".to_owned(),
        "about an hour" => return "1 h".to_owned(),
        _ => {}
    }
    let mut words = lower.split_whitespace();
    let (Some(amount), Some(unit)) = (words.next(), words.next()) else {
        return age.to_owned();
    };
    let amount = if amount == "a" || amount == "an" {
        "1"
    } else {
        amount
    };
    let plural = amount != "1";
    let unit = match unit.trim_end_matches('s') {
        "second" => "s",
        "minute" => "min",
        "hour" => "h",
        "day" if plural => "dias",
        "day" => "dia",
        "week" if plural => "semanas",
        "week" => "semana",
        "month" if plural => "meses",
        "month" => "mês",
        "year" if plural => "anos",
        "year" => "ano",
        _ => return age.to_owned(),
    };
    format!("{amount} {unit}")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Health {
    Healthy,
    Unhealthy,
    Starting,
}

impl Health {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Healthy => "saudável",
            Self::Unhealthy => "com falha",
            Self::Starting => "verificando",
        }
    }
}

pub(crate) fn health_from_status(status: &str) -> Option<Health> {
    let status = status.to_ascii_lowercase();
    if status.contains("(healthy)") {
        Some(Health::Healthy)
    } else if status.contains("(unhealthy)") {
        Some(Health::Unhealthy)
    } else if status.contains("health: starting") {
        Some(Health::Starting)
    } else {
        None
    }
}

/// The card's status line, e.g. "rodando · há 12 min" or "parado há 2 h".
pub(crate) fn status_label(state: ContainerState, status: &str) -> String {
    let status = status.trim();
    match state {
        ContainerState::Running => {
            let age = status
                .strip_prefix("Up ")
                .map(|rest| rest.split(" (").next().unwrap_or(rest))
                .map(short_age);
            match (health_from_status(status), age) {
                (Some(Health::Healthy), _) => "rodando · saudável".to_owned(),
                (Some(Health::Unhealthy), _) => "rodando · com falha".to_owned(),
                (Some(Health::Starting), _) => "rodando · verificando saúde".to_owned(),
                (None, Some(age)) => format!("rodando · há {age}"),
                (None, None) => "rodando".to_owned(),
            }
        }
        ContainerState::Paused => "pausado".to_owned(),
        ContainerState::Restarting => "reiniciando…".to_owned(),
        ContainerState::Removing => "removendo…".to_owned(),
        ContainerState::Created => "criado, nunca iniciado".to_owned(),
        ContainerState::Dead => "travado (dead)".to_owned(),
        ContainerState::Exited => {
            let code = status
                .strip_prefix("Exited (")
                .and_then(|rest| rest.split_once(')'))
                .map(|(code, rest)| (code.trim().to_owned(), rest.trim()));
            match code {
                Some((code, rest)) => {
                    let age = rest.strip_suffix(" ago").map(short_age);
                    match (code.as_str(), age) {
                        ("0", Some(age)) => format!("parado há {age}"),
                        ("0", None) => "parado".to_owned(),
                        (code, Some(age)) => format!("saiu com erro ({code}) há {age}"),
                        (code, None) => format!("saiu com erro ({code})"),
                    }
                }
                None => "parado".to_owned(),
            }
        }
        ContainerState::Unknown => status.to_owned(),
    }
}

/// How a container came to belong to a project.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Association {
    /// Linked by hand from the panel.
    Manual,
    /// Its compose working directory is the project folder or inside it.
    Compose,
    /// It carries a `kikito.project` label naming the project.
    Label,
}

impl Association {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Compose => "compose",
            Self::Label => "label",
        }
    }
}

/// What the association rules need to know about a Kikito project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProjectRef {
    pub id: ProjectId,
    pub name: String,
    /// Normalized folder, as `normalize_path_key` produces it.
    pub path_key: String,
}

fn path_is_within(path_key: &str, folder_key: &str) -> bool {
    if path_key == folder_key {
        return true;
    }
    let Some(rest) = path_key.strip_prefix(folder_key) else {
        return false;
    };
    folder_key.ends_with(['\\', '/']) || rest.starts_with(['\\', '/'])
}

/// Project whose folder holds the compose working directory, the innermost one when folders
/// nest.
pub(crate) fn project_for_path_key(path_key: &str, projects: &[ProjectRef]) -> Option<ProjectId> {
    projects
        .iter()
        .filter(|project| path_is_within(path_key, &project.path_key))
        .max_by_key(|project| project.path_key.len())
        .map(|project| project.id)
}

/// Project a container belongs to without looking at manual links. `working_dir_key` is the
/// normalized compose working directory.
pub(crate) fn automatic_project(
    container: &ContainerSummary,
    working_dir_key: Option<&str>,
    projects: &[ProjectRef],
) -> Option<(ProjectId, Association)> {
    if let Some(project) = working_dir_key.and_then(|key| project_for_path_key(key, projects)) {
        return Some((project, Association::Compose));
    }
    let label = container.kikito_project.as_deref()?;
    projects
        .iter()
        .find(|project| project.name.eq_ignore_ascii_case(label) || project.id.to_string() == label)
        .map(|project| (project.id, Association::Label))
}

/// Project a container belongs to: a manual link (or explicit removal) wins over the automatic
/// rules.
pub(crate) fn resolve_project(
    container: &ContainerSummary,
    working_dir_key: Option<&str>,
    links: &ContainerLinks,
    projects: &[ProjectRef],
) -> Option<(ProjectId, Association)> {
    match links.get(&container.name) {
        Some(Some(project)) => projects
            .iter()
            .any(|known| known.id == project)
            .then_some((project, Association::Manual)),
        Some(None) => None,
        None => automatic_project(container, working_dir_key, projects),
    }
}

/// A container with the project it resolved to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContainerRow {
    pub container: ContainerSummary,
    pub project: Option<(ProjectId, Association)>,
}

impl ContainerRow {
    pub(crate) fn project_id(&self) -> Option<ProjectId> {
        self.project.map(|(project, _)| project)
    }

    /// Tag beside the name: how it got into the project, or "sem projeto".
    pub(crate) fn via_label(&self) -> String {
        match (self.project, self.container.compose_project.as_deref()) {
            (Some((_, Association::Compose)), _) => "compose".to_owned(),
            (Some((_, association)), _) => association.label().to_owned(),
            (None, Some(compose)) => format!("compose · {compose}"),
            (None, None) => "sem projeto".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Scope {
    /// Containers of the selected project.
    Project,
    /// Every local container, grouped by project.
    All,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ContainerGroup {
    pub title: String,
    pub show_header: bool,
    pub rows: Vec<ContainerRow>,
}

fn matches_filter(row: &ContainerRow, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    let filter = filter.to_lowercase();
    [
        Some(row.container.name.as_str()),
        Some(row.container.image.as_str()),
        row.container.compose_project.as_deref(),
        row.container.compose_service.as_deref(),
    ]
    .into_iter()
    .flatten()
    .any(|field| field.to_lowercase().contains(&filter))
}

fn by_compose_project(rows: Vec<ContainerRow>) -> BTreeMap<Option<String>, Vec<ContainerRow>> {
    let mut groups: BTreeMap<Option<String>, Vec<ContainerRow>> = BTreeMap::new();
    for row in rows {
        groups
            .entry(row.container.compose_project.clone())
            .or_default()
            .push(row);
    }
    groups
}

fn sorted(mut rows: Vec<ContainerRow>) -> Vec<ContainerRow> {
    rows.sort_by(|a, b| {
        a.container
            .name
            .to_lowercase()
            .cmp(&b.container.name.to_lowercase())
    });
    rows
}

/// Rows of the selected scope, filtered and grouped the way the panel lists them.
pub(crate) fn group_rows(
    rows: &[ContainerRow],
    scope: Scope,
    selected: Option<&ProjectRef>,
    projects: &[ProjectRef],
    filter: &str,
) -> Vec<ContainerGroup> {
    let visible: Vec<ContainerRow> = rows
        .iter()
        .filter(|row| matches_filter(row, filter.trim()))
        .cloned()
        .collect();
    match scope {
        Scope::Project => {
            let Some(selected) = selected else {
                return Vec::new();
            };
            let own: Vec<ContainerRow> = visible
                .into_iter()
                .filter(|row| row.project_id() == Some(selected.id))
                .collect();
            let compose_groups = by_compose_project(own);
            let show_header = compose_groups.len() > 1;
            compose_groups
                .into_iter()
                .map(|(compose, rows)| ContainerGroup {
                    title: compose.unwrap_or_else(|| "Avulsos".to_owned()),
                    show_header,
                    rows: sorted(rows),
                })
                .collect()
        }
        Scope::All => {
            let mut by_project: BTreeMap<Option<ProjectId>, Vec<ContainerRow>> = BTreeMap::new();
            for row in visible {
                by_project.entry(row.project_id()).or_default().push(row);
            }
            let mut groups = Vec::new();
            if let Some(selected) = selected
                && let Some(rows) = by_project.remove(&Some(selected.id))
            {
                groups.push(ContainerGroup {
                    title: format!("{} · este projeto", selected.name),
                    show_header: true,
                    rows: sorted(rows),
                });
            }
            let mut others: Vec<(String, Vec<ContainerRow>)> = by_project
                .iter()
                .filter_map(|(project, rows)| {
                    let project = (*project)?;
                    let name = projects
                        .iter()
                        .find(|known| known.id == project)
                        .map(|known| known.name.clone())?;
                    Some((name, rows.clone()))
                })
                .collect();
            others.sort_by_key(|(name, _)| name.to_lowercase());
            groups.extend(others.into_iter().map(|(title, rows)| ContainerGroup {
                title,
                show_header: true,
                rows: sorted(rows),
            }));
            if let Some(rows) = by_project.remove(&None) {
                for (compose, rows) in by_compose_project(rows) {
                    groups.push(ContainerGroup {
                        title: match compose {
                            Some(compose) => format!("Sem projeto · {compose}"),
                            None => "Sem projeto".to_owned(),
                        },
                        show_header: true,
                        rows: sorted(rows),
                    });
                }
            }
            groups
        }
    }
}

pub(crate) fn running_count<'a>(rows: impl IntoIterator<Item = &'a ContainerRow>) -> usize {
    rows.into_iter()
        .filter(|row| row.container.state.is_active())
        .count()
}

/// The mono line above the list, e.g. "fixture · 3 vinculados · 2 rodando".
pub(crate) fn summary_line(
    rows: &[ContainerRow],
    scope: Scope,
    selected: Option<&ProjectRef>,
) -> String {
    match (scope, selected) {
        (Scope::Project, Some(selected)) => {
            let own: Vec<&ContainerRow> = rows
                .iter()
                .filter(|row| row.project_id() == Some(selected.id))
                .collect();
            format!(
                "{} · {} {} · {} rodando",
                selected.name,
                own.len(),
                if own.len() == 1 {
                    "vinculado"
                } else {
                    "vinculados"
                },
                running_count(own)
            )
        }
        (Scope::Project, None) | (Scope::All, _) => format!(
            "Docker local · {} {} · {} rodando",
            rows.len(),
            if rows.len() == 1 {
                "container"
            } else {
                "containers"
            },
            running_count(rows)
        ),
    }
}

/// A `docker logs --timestamps` line with its RFC 3339 prefix shortened to the local time,
/// e.g. "14:02:11  LOG: ready".
pub(crate) fn format_log_line<Tz: TimeZone>(raw: &str, timezone: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let raw = raw.trim_end_matches(['\r', '\n']);
    let Some((timestamp, rest)) = raw.split_once(' ') else {
        return raw.to_owned();
    };
    match DateTime::parse_from_rfc3339(timestamp) {
        Ok(time) => format!(
            "{}  {rest}",
            time.with_timezone(timezone).format("%H:%M:%S")
        ),
        Err(_) => raw.to_owned(),
    }
}

pub(crate) fn is_error_line(line: &str) -> bool {
    let line = line.to_lowercase();
    ["error", "erro", "fatal", "panic", "exception", "traceback"]
        .iter()
        .any(|needle| line.contains(needle))
}

/// Whether a log line passes a filter: a case-insensitive regex, or plain text when the filter is
/// not a valid regex.
pub(crate) fn log_matcher(filter: &str, errors_only: bool) -> impl Fn(&str) -> bool + use<> {
    let filter = filter.trim();
    let regex = (!filter.is_empty())
        .then(|| {
            regex::RegexBuilder::new(filter)
                .case_insensitive(true)
                .build()
                .ok()
        })
        .flatten();
    let lowered = filter.to_lowercase();
    move |line| {
        (!errors_only || is_error_line(line))
            && match &regex {
                Some(regex) => regex.is_match(line),
                None => lowered.is_empty() || line.to_lowercase().contains(&lowered),
            }
    }
}

pub(crate) fn filter_log_lines<'a>(
    lines: impl IntoIterator<Item = &'a String>,
    filter: &str,
    errors_only: bool,
) -> Vec<&'a str> {
    let matches = log_matcher(filter, errors_only);
    lines
        .into_iter()
        .map(String::as_str)
        .filter(|line| matches(line))
        .collect()
}

/// Why a docker command failed, as far as the panel needs to tell.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FailureKind {
    /// The host address of a published port is taken, e.g. "0.0.0.0:5432".
    PortInUse(String),
    NoSuchContainer,
    DaemonUnavailable,
    Other,
}

pub(crate) fn classify_failure(stderr: &str) -> FailureKind {
    let lower = stderr.to_lowercase();
    if let Some(port) = port_in_use(stderr) {
        return FailureKind::PortInUse(port);
    }
    if lower.contains("no such container") {
        FailureKind::NoSuchContainer
    } else if lower.contains("cannot connect to the docker daemon")
        || lower.contains("error during connect")
        || lower.contains("docker daemon is not running")
        || lower.contains("the system cannot find the file specified")
    {
        FailureKind::DaemonUnavailable
    } else {
        FailureKind::Other
    }
}

/// The host address in "0.0.0.0:5432", "0.0.0.0:5432/tcp" or "[::]:5432:172.17.0.2:5432/tcp".
fn host_address(binding: &str) -> Option<String> {
    let port_start = match binding.find("]:") {
        Some(end) => end + 2,
        None => binding.find(':')? + 1,
    };
    let digits = binding[port_start..]
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits > 0).then(|| binding[..port_start + digits].to_owned())
}

fn port_in_use(stderr: &str) -> Option<String> {
    // Only ASCII case changes, so offsets found here are valid in `stderr`.
    let lower = stderr.to_ascii_lowercase();
    if let Some((_, rest)) = lower.split_once("failed to bind host port ") {
        let rest = rest.strip_prefix("for ").unwrap_or(rest);
        return host_address(rest.split_whitespace().next()?);
    }
    if let Some(start) = lower.find("bind for ") {
        let rest = &stderr[start + "bind for ".len()..];
        let address = rest.split_whitespace().next()?;
        return Some(address.to_owned());
    }
    if lower.contains("ports are not available") || lower.contains("address already in use") {
        if let Some(start) = lower.find("exposing port ") {
            let rest = &stderr[start + "exposing port ".len()..];
            let mut words = rest.split_whitespace();
            let first = words.next()?;
            let address = if first.eq_ignore_ascii_case("tcp") || first.eq_ignore_ascii_case("udp")
            {
                words.next()?
            } else {
                first
            };
            return Some(address.to_owned());
        }
        if let Some(start) = lower.find("listen tcp ") {
            let rest = &stderr[start + "listen tcp ".len()..];
            let address = rest.split(':').take(2).collect::<Vec<_>>().join(":");
            return (!address.is_empty()).then_some(address);
        }
    }
    None
}

/// Host port of an address such as "0.0.0.0:5432" or "[::]:5432".
pub(crate) fn port_of_address(address: &str) -> &str {
    address.rsplit(':').next().unwrap_or(address)
}

/// Whether a published host port, which may be a range such as "8000-8005", includes `port`.
fn includes_port(published: &str, port: &str) -> bool {
    if published == port {
        return true;
    }
    let number = |text: &str| text.parse::<u16>().ok();
    published
        .split_once('-')
        .and_then(|(first, last)| Some(number(first)?..=number(last)?))
        .zip(number(port))
        .is_some_and(|(range, port)| range.contains(&port))
}

/// Another active container publishing the same host port, which is the usual cause of a
/// [`FailureKind::PortInUse`].
pub(crate) fn container_holding_port<'a>(
    rows: &'a [ContainerRow],
    port: &str,
    except_id: &str,
) -> Option<&'a ContainerRow> {
    rows.iter().find(|row| {
        row.container.id != except_id
            && row.container.state.is_active()
            && row
                .container
                .ports
                .iter()
                .any(|published| includes_port(&published.host_port, port))
    })
}

/// The first line of a docker error, without the CLI's "Error response from daemon:" prefix.
pub(crate) fn short_error(stderr: &str) -> String {
    let line = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("o Docker não respondeu");
    line.strip_prefix("Error response from daemon: ")
        .or_else(|| line.strip_prefix("Error: "))
        .unwrap_or(line)
        .to_owned()
}

/// Whether an environment variable's value is a secret the panel masks until revealed.
pub(crate) fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    [
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "TOKEN",
        "API_KEY",
        "PRIVATE",
        "CREDENTIAL",
    ]
    .iter()
    .any(|needle| key.contains(needle))
        || key.ends_with("_KEY")
}

/// Compose files Docker looks for in a project folder, in its order of preference.
pub(crate) const COMPOSE_FILES: [&str; 4] = [
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
];

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
