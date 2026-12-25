//! Finds the services of a project from the files its tools already use.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value as Json;
use serde_yaml::Value as Yaml;

use crate::{Environment, Ready, Service, ServiceKind, port_free};

/// Projects keep the front and the API one or two folders down.
pub(crate) const MAX_DEPTH: usize = 2;
const MAX_FOLDERS: usize = 400;
const IGNORED_FOLDERS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "bin",
    "obj",
    "vendor",
    "venv",
    "coverage",
    "ios",
    "android",
];
const COMPOSE_FILES: &[&str] = &[
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
];
const ENV_FILES: &[&str] = &[".env.local", ".env.development", ".env", ".env.example"];
const SLOW_START_SECONDS: u64 = 180;

/// A service found in the project, not yet part of an environment.
#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub service: Service,
    pub selected: bool,
    /// Why the suggestion differs from the project's files, or is not selected.
    pub note: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl PackageManager {
    pub(crate) fn program(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    pub(crate) fn run(self, script: &str, arguments: &str) -> String {
        let program = self.program();
        match (self, arguments) {
            (_, "") => format!("{program} run {script}"),
            (Self::Npm, arguments) => format!("npm run {script} -- {arguments}"),
            (Self::Pnpm | Self::Yarn | Self::Bun, arguments) => {
                format!("{program} run {script} {arguments}")
            }
        }
    }
}

pub(crate) fn package_manager(folder: &Path) -> PackageManager {
    for folder in folder.ancestors().take(MAX_DEPTH + 1) {
        for (file, manager) in [
            ("pnpm-lock.yaml", PackageManager::Pnpm),
            ("yarn.lock", PackageManager::Yarn),
            ("bun.lock", PackageManager::Bun),
            ("bun.lockb", PackageManager::Bun),
            ("package-lock.json", PackageManager::Npm),
        ] {
            if folder.join(file).is_file() {
                return manager;
            }
        }
    }
    PackageManager::Npm
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Database,
    Api,
    Front,
    Other,
}

struct Candidate {
    service: Service,
    role: Role,
    selected: bool,
    note: Option<String>,
    env: HashMap<String, String>,
}

/// Services found in `project`, or in `scan` when the search is for another folder. Paths are
/// written relative to `project` when possible.
pub fn detect(project: &Path, scan: &Path) -> Vec<Detected> {
    detect_with(project, scan, port_free)
}

fn detect_with(project: &Path, scan: &Path, is_free: impl Fn(u16) -> bool) -> Vec<Detected> {
    let mut candidates = Vec::new();
    for folder in folders(scan) {
        let relative = relative_folder(project, &folder);
        candidates.extend(compose_services(&folder, &relative));
        candidates.extend(
            node_service(&folder, &relative)
                .or_else(|| dotnet_service(&folder, &relative))
                .or_else(|| java_service(&folder, &relative))
                .or_else(|| flutter_service(&folder, &relative)),
        );
    }
    candidates.extend(start_scripts(scan, &relative_folder(project, scan)));
    candidates.sort_by_key(|candidate| match candidate.role {
        Role::Database => 0,
        Role::Api => 1,
        Role::Front => 2,
        Role::Other => 3,
    });
    make_names_unique(&mut candidates);
    link(&mut candidates);
    separate_ports(&mut candidates, is_free);
    if !candidates.iter().any(|candidate| candidate.selected) {
        // Nothing was recognized, so offer every service that has no reason against it.
        for candidate in &mut candidates {
            candidate.selected = candidate.note.is_none();
        }
    }
    candidates
        .into_iter()
        .map(|candidate| Detected {
            service: candidate.service,
            selected: candidate.selected,
            note: candidate.note,
        })
        .collect()
}

/// An environment with the selected services, without the links to those left out.
pub fn environment_from(name: &str, detected: &[Detected]) -> Environment {
    let selected: HashSet<&str> = detected
        .iter()
        .filter(|item| item.selected)
        .map(|item| item.service.name.as_str())
        .collect();
    let left_out: Vec<&str> = detected
        .iter()
        .filter(|item| !item.selected)
        .map(|item| item.service.name.as_str())
        .collect();
    let services = detected
        .iter()
        .filter(|item| item.selected)
        .map(|item| {
            let mut service = item.service.clone();
            service
                .after
                .retain(|name| selected.contains(name.as_str()));
            for name in &left_out {
                for variable in service
                    .variables_with_port_of(name)
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
                {
                    service.variables.remove(&variable);
                }
            }
            service
        })
        .collect();
    Environment {
        name: name.to_owned(),
        instructions: String::new(),
        services,
    }
}

/// `root` and the folders inside it that may hold a service, closest first.
pub fn folders(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let mut level = vec![root.to_path_buf()];
    for _ in 0..MAX_DEPTH {
        let mut next = Vec::new();
        for folder in &level {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            next.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
                path.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    !name.starts_with('.') && !IGNORED_FOLDERS.contains(&name.as_ref())
                }) && path.is_dir()
            }));
        }
        next.sort();
        found.extend(next.iter().cloned());
        level = next;
        if found.len() >= MAX_FOLDERS {
            found.truncate(MAX_FOLDERS);
            break;
        }
    }
    found
}

/// Uses `/`, which every shell and system accepts, and `..` for neighbor folders.
pub(crate) fn relative_folder(project: &Path, folder: &Path) -> String {
    let parts = |path: &Path| -> Vec<String> {
        path.components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect()
    };
    let (from, to) = (parts(project), parts(folder));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return folder.to_string_lossy().into_owned();
    }
    std::iter::repeat_n("..".to_owned(), from.len() - common)
        .chain(to[common..].iter().cloned())
        .collect::<Vec<_>>()
        .join("/")
}

fn folder_name(folder: &Path) -> String {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().replace(['{', '}'], ""))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "projeto".to_owned())
}

/// Variables of the folder's `.env` files; the ones the tools read first win.
fn read_env(folder: &Path) -> HashMap<String, String> {
    let mut variables = HashMap::new();
    for file in ENV_FILES {
        let Ok(text) = fs::read_to_string(folder.join(file)) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                continue;
            }
            if let Some((name, value)) = line.split_once('=') {
                let value = value.trim().trim_matches(['"', '\'']);
                variables
                    .entry(name.trim().to_owned())
                    .or_insert_with(|| value.to_owned());
            }
        }
    }
    variables
}

fn env_port(env: &HashMap<String, String>, name: &str) -> Option<u16> {
    env.get(name)?.parse().ok().filter(|port| *port > 0)
}

fn capture_port(text: &str, pattern: &str) -> Option<u16> {
    Regex::new(pattern)
        .ok()?
        .captures(text)?
        .get(1)?
        .as_str()
        .parse()
        .ok()
}

/// Names that go into a command line must not carry shell syntax.
pub(crate) fn is_plain_word(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-:".contains(character))
}

fn compose_services(folder: &Path, relative: &str) -> Vec<Candidate> {
    let Some(contents) = COMPOSE_FILES
        .iter()
        .find_map(|file| fs::read_to_string(folder.join(file)).ok())
    else {
        return Vec::new();
    };
    let Ok(document) = serde_yaml::from_str::<Yaml>(&contents) else {
        return Vec::new();
    };
    let Some(services) = document.get("services").and_then(Yaml::as_mapping) else {
        return Vec::new();
    };
    let env = read_env(folder);
    services
        .iter()
        .filter_map(|(name, definition)| {
            let name = name.as_str().filter(|name| is_plain_word(name))?;
            let published = definition
                .get("ports")
                .and_then(Yaml::as_sequence)
                .and_then(|ports| ports.iter().find_map(|port| published_port(port, &env)));
            let builds = definition.get("build").is_some();
            let mut service = Service {
                name: name.to_owned(),
                kind: ServiceKind::Container,
                folder: relative.to_owned(),
                command: format!("docker compose up -d {name}"),
                timeout_seconds: 90,
                ..Service::default()
            };
            match published {
                Some(Published { port, variable }) => {
                    service.port = Some(port);
                    service.ready = if definition.get("healthcheck").is_some() {
                        Ready::Healthy
                    } else {
                        Ready::Port
                    };
                    if let Some(variable) = variable {
                        service.variables.insert(variable, "{porta}".to_owned());
                    }
                }
                None => service.ready = Ready::Finished,
            }
            Some(Candidate {
                service,
                role: if builds { Role::Other } else { Role::Database },
                selected: !builds,
                note: builds.then(|| "construído pelo Docker".to_owned()),
                env: HashMap::new(),
            })
        })
        .collect()
}

#[derive(Debug, Eq, PartialEq)]
struct Published {
    port: u16,
    /// Variable of the compose file that sets the port.
    variable: Option<String>,
}

fn published_port(definition: &Yaml, env: &HashMap<String, String>) -> Option<Published> {
    let host = match definition {
        Yaml::String(text) => Regex::new(r"^(?:[0-9.]+:|\[[^\]]*\]:)?(\$\{[^}]*\}|\d+):")
            .ok()?
            .captures(text)?[1]
            .to_owned(),
        Yaml::Mapping(_) => match definition.get("published")? {
            Yaml::String(text) => text.clone(),
            Yaml::Number(number) => number.to_string(),
            _ => return None,
        },
        _ => return None,
    };
    if let Ok(port) = host.parse() {
        return Some(Published {
            port,
            variable: None,
        });
    }
    let captures = Regex::new(r"^\$\{([A-Za-z_][A-Za-z0-9_]*)(?::?[-?]([^}]*))?\}$")
        .ok()?
        .captures(&host)?;
    let variable = captures[1].to_owned();
    let port = env_port(env, &variable)
        .or_else(|| captures.get(2).and_then(|port| port.as_str().parse().ok()))?;
    Some(Published {
        port,
        variable: Some(variable),
    })
}

fn node_service(folder: &Path, relative: &str) -> Option<Candidate> {
    let package: Json =
        serde_json::from_str(&fs::read_to_string(folder.join("package.json")).ok()?).ok()?;
    let scripts = package.get("scripts")?.as_object()?;
    let (script, line) = ["dev", "start:dev", "develop", "start", "serve"]
        .into_iter()
        .find_map(|name| Some((name, scripts.get(name)?.as_str()?)))?;
    let depends_on = |name: &str| {
        ["dependencies", "devDependencies"].iter().any(|group| {
            package
                .get(group)
                .and_then(|group| group.get(name))
                .is_some()
        })
    };
    let manager = package_manager(folder);
    let env = read_env(folder);
    let script_port = capture_port(line, r"(?:--port|-p)[ =](\d{2,5})\b");
    let mut service = Service {
        name: folder_name(folder),
        folder: relative.to_owned(),
        command: manager.run(script, ""),
        ..Service::default()
    };
    let port_by_argument = |service: &mut Service, port: u16, argument: &str| {
        service.port = Some(port);
        service.command = manager.run(script, &format!("{argument} {{porta}}"));
    };
    let port_by_variable = |service: &mut Service, port: u16| {
        service.port = Some(port);
        service
            .variables
            .insert("PORT".to_owned(), "{porta}".to_owned());
    };
    let role = if depends_on("expo") || depends_on("react-native") {
        service.ready = Ready::Opened;
        Role::Front
    } else if depends_on("next") {
        match script_port {
            Some(port) => port_by_argument(&mut service, port, "-p"),
            None => port_by_variable(&mut service, env_port(&env, "PORT").unwrap_or(3000)),
        }
        Role::Front
    } else if depends_on("vite") && line.contains("vite") {
        let configured = ["vite.config.ts", "vite.config.js", "vite.config.mts"]
            .iter()
            .find_map(|file| fs::read_to_string(folder.join(file)).ok())
            .and_then(|config| capture_port(&config, r"\bport:\s*(\d{2,5})\b"));
        let port = script_port.or(configured).unwrap_or(5173);
        port_by_argument(&mut service, port, "--port");
        Role::Front
    } else if depends_on("react-scripts") {
        port_by_variable(&mut service, env_port(&env, "PORT").unwrap_or(3000));
        Role::Front
    } else {
        let serves = ["@nestjs/core", "express", "fastify", "koa", "hono"]
            .iter()
            .any(|name| depends_on(name));
        let port = env_port(&env, "PORT").or_else(|| serves.then_some(3000));
        match port {
            Some(port) => port_by_variable(&mut service, port),
            None => service.ready = Ready::Opened,
        }
        if serves { Role::Api } else { Role::Other }
    };
    // A root that only runs its workspaces would start them twice.
    let runs_workspaces = package.get("workspaces").is_some()
        || folder.join("pnpm-workspace.yaml").is_file()
        || ["turbo", "nx ", "concurrently", "lerna"]
            .iter()
            .any(|tool| line.contains(tool));
    Some(Candidate {
        service,
        role: if runs_workspaces { Role::Other } else { role },
        selected: role != Role::Other && !runs_workspaces,
        note: runs_workspaces.then(|| "inicia vários de uma vez".to_owned()),
        env,
    })
}

fn dotnet_service(folder: &Path, relative: &str) -> Option<Candidate> {
    let text = fs::read_to_string(folder.join("Properties/launchSettings.json")).ok()?;
    let settings: Json = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let port = settings
        .get("profiles")?
        .as_object()?
        .values()
        .filter_map(|profile| profile.get("applicationUrl")?.as_str())
        .find_map(|urls| capture_port(urls, r"http://[^;:]+:(\d+)"))
        .unwrap_or(5000);
    Some(Candidate {
        service: Service {
            name: folder_name(folder),
            folder: relative.to_owned(),
            command: "dotnet run --urls http://localhost:{porta}".to_owned(),
            port: Some(port),
            timeout_seconds: SLOW_START_SECONDS,
            ..Service::default()
        },
        role: Role::Api,
        selected: true,
        note: None,
        env: read_env(folder),
    })
}

fn java_service(folder: &Path, relative: &str) -> Option<Candidate> {
    let uses_spring = |file: &str| {
        fs::read_to_string(folder.join(file)).is_ok_and(|text| text.contains("spring-boot"))
    };
    let wrapper = |unix: &str, windows: &str, installed: &str| {
        if cfg!(windows) && folder.join(windows).is_file() {
            format!("./{windows}")
        } else if !cfg!(windows) && folder.join(unix).is_file() {
            format!("./{unix}")
        } else {
            installed.to_owned()
        }
    };
    let command = if uses_spring("pom.xml") {
        format!("{} spring-boot:run", wrapper("mvnw", "mvnw.cmd", "mvn"))
    } else if uses_spring("build.gradle") || uses_spring("build.gradle.kts") {
        format!("{} bootRun", wrapper("gradlew", "gradlew.bat", "gradle"))
    } else {
        return None;
    };
    let resources = folder.join("src/main/resources");
    let port = fs::read_to_string(resources.join("application.properties"))
        .ok()
        .and_then(|text| capture_port(&text, r"server\.port\s*=\s*(\d+)"))
        .or_else(|| {
            let text = fs::read_to_string(resources.join("application.yml")).ok()?;
            capture_port(&text, r"(?s)\bserver:\s*\n\s+port:\s*(\d+)")
        })
        .unwrap_or(8080);
    Some(Candidate {
        service: Service {
            name: folder_name(folder),
            folder: relative.to_owned(),
            command,
            port: Some(port),
            timeout_seconds: SLOW_START_SECONDS,
            variables: BTreeMap::from([("SERVER_PORT".to_owned(), "{porta}".to_owned())]),
            ..Service::default()
        },
        role: Role::Api,
        selected: true,
        note: None,
        env: read_env(folder),
    })
}

fn flutter_service(folder: &Path, relative: &str) -> Option<Candidate> {
    let pubspec = fs::read_to_string(folder.join("pubspec.yaml")).ok()?;
    pubspec.contains("sdk: flutter").then(|| Candidate {
        service: Service {
            name: folder_name(folder),
            folder: relative.to_owned(),
            command: "flutter run".to_owned(),
            ready: Ready::Opened,
            ..Service::default()
        },
        role: Role::Front,
        selected: true,
        note: None,
        env: HashMap::new(),
    })
}

fn start_scripts(folder: &Path, relative: &str) -> Vec<Candidate> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("start") && is_plain_word(name))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let command = match Path::new(&name).extension()?.to_str()? {
                "ps1" if cfg!(windows) => format!("powershell -File ./{name}"),
                "bat" | "cmd" if cfg!(windows) => format!("cmd /c {name}"),
                "sh" if !cfg!(windows) => format!("sh ./{name}"),
                _ => return None,
            };
            Some(Candidate {
                service: Service {
                    name,
                    folder: relative.to_owned(),
                    command,
                    ready: Ready::Opened,
                    ..Service::default()
                },
                role: Role::Other,
                selected: false,
                note: Some("script da pasta".to_owned()),
                env: HashMap::new(),
            })
        })
        .collect()
}

fn make_names_unique(candidates: &mut [Candidate]) {
    let mut used = HashSet::new();
    for candidate in candidates {
        let base = candidate.service.name.clone();
        let mut name = base.clone();
        let mut number = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{base} {number}");
            number += 1;
        }
        candidate.service.name = name;
    }
}

/// Finds who depends on whom from the local addresses in the `.env` files.
fn link(candidates: &mut [Candidate]) {
    let known: Vec<(String, Role, Option<u16>, bool)> = candidates
        .iter()
        .map(|candidate| {
            (
                candidate.service.name.clone(),
                candidate.role,
                candidate.service.port,
                candidate.selected,
            )
        })
        .collect();
    let Ok(local_port) = Regex::new(r"(?:localhost|127\.0\.0\.1):(\d{2,5})") else {
        return;
    };
    // Only plain addresses are copied to the environment: anything else may carry a password.
    let Ok(plain_address) = Regex::new(
        r"^((?:http|ws)://(?:localhost|127\.0\.0\.1):)(\d{2,5})((?:/[A-Za-z0-9._/-]*)?)$",
    ) else {
        return;
    };
    for candidate in candidates {
        if candidate.role == Role::Other {
            continue;
        }
        let mut after: Vec<String> = Vec::new();
        let mut env: Vec<(&String, &String)> = candidate.env.iter().collect();
        env.sort();
        for (variable, value) in env {
            let target = local_port
                .captures(value)
                .and_then(|port| port[1].parse::<u16>().ok())
                .and_then(|port| {
                    known.iter().find(|(name, _, known_port, _)| {
                        *known_port == Some(port) && *name != candidate.service.name
                    })
                });
            let Some((name, role, _, _)) = target else {
                continue;
            };
            if let Some(parts) = plain_address.captures(value) {
                candidate.service.variables.insert(
                    variable.clone(),
                    format!("{}{{{name}.porta}}{}", &parts[1], &parts[3]),
                );
            }
            // An API knows its front's address for CORS, but doesn't wait for it.
            if starts_before(*role, candidate.role) && !after.contains(name) {
                after.push(name.clone());
            }
        }
        if after.is_empty() {
            let wanted = match candidate.role {
                Role::Api => Some(Role::Database),
                Role::Front => Some(Role::Api),
                Role::Database | Role::Other => None,
            };
            let options: Vec<&String> = known
                .iter()
                .filter(|(_, role, _, selected)| Some(*role) == wanted && *selected)
                .map(|(name, ..)| name)
                .collect();
            if let [only] = options.as_slice() {
                after.push((*only).clone());
            }
        }
        candidate.service.after = after;
    }
}

fn starts_before(first: Role, second: Role) -> bool {
    matches!(
        (first, second),
        (Role::Database, Role::Api | Role::Front) | (Role::Api, Role::Front)
    )
}

/// Gives another port to services that would fight for the same one.
fn separate_ports(candidates: &mut [Candidate], is_free: impl Fn(u16) -> bool) {
    let mut taken: HashSet<u16> = candidates
        .iter()
        .filter_map(|candidate| candidate.service.port)
        .collect();
    let mut used = HashSet::new();
    for candidate in candidates {
        let Some(port) = candidate.service.port else {
            continue;
        };
        let repeated = !used.insert(port);
        // A container already running holds its own port.
        let busy = candidate.service.kind != ServiceKind::Container && !is_free(port);
        if !(repeated || busy) || !candidate.service.uses_own_port() {
            continue;
        }
        let free = (port..=u16::MAX)
            .skip(1)
            .take(200)
            .find(|candidate| !taken.contains(candidate) && is_free(*candidate));
        if let Some(free) = free {
            taken.insert(free);
            used.insert(free);
            candidate.service.port = Some(free);
            candidate.note = Some(if repeated {
                format!("era {port}, repetida")
            } else {
                format!("era {port}, em uso")
            });
        }
    }
}

#[cfg(test)]
#[path = "detect_tests.rs"]
mod tests;
