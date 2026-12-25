use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const OWN_PORT: &str = "{porta}";
const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const MAX_RESTARTS: u32 = 10;

/// Port in use by each service, by name.
pub type Ports = HashMap<String, u16>;

/// The contents of `.kikito/ambientes.yaml`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    #[serde(default, rename = "ambientes")]
    pub environments: Vec<Environment>,
}

impl Project {
    /// The environment called like `known`, when it is not the same anymore.
    pub fn changed_since(&self, known: &Environment) -> Option<&Environment> {
        self.environments
            .iter()
            .find(|environment| environment.name == known.name)
            .filter(|environment| *environment != known)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(
        default,
        rename = "instrucoes",
        skip_serializing_if = "String::is_empty"
    )]
    pub instructions: String,
    #[serde(default, rename = "servicos")]
    pub services: Vec<Service>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum ServiceKind {
    #[serde(rename = "container")]
    Container,
    /// Stays running until stopped.
    #[default]
    #[serde(rename = "comando")]
    Command,
    /// Runs and ends, such as migrations.
    #[serde(rename = "preparacao")]
    Preparation,
}

impl ServiceKind {
    pub const ALL: [Self; 3] = [Self::Container, Self::Command, Self::Preparation];

    pub fn label(self) -> &'static str {
        match self {
            Self::Container => "Container",
            Self::Command => "Comando",
            Self::Preparation => "Preparação",
        }
    }
}

/// What tells that a service is ready, so the ones that wait for it can start.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Ready {
    #[default]
    Port,
    /// An `http://` URL, or a path on the service's own port.
    Address(String),
    Finished,
    Healthy,
    Opened,
}

impl Ready {
    fn as_text(&self) -> &str {
        match self {
            Self::Port => "porta",
            Self::Address(address) => address,
            Self::Finished => "termina",
            Self::Healthy => "saudavel",
            Self::Opened => "aberto",
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Port => "porta responde".to_owned(),
            Self::Address(address) => format!("{address} responde"),
            Self::Finished => "comando termina".to_owned(),
            Self::Healthy => "container saudável".to_owned(),
            Self::Opened => "aberto".to_owned(),
        }
    }
}

impl Serialize for Ready {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_text())
    }
}

impl<'de> Deserialize<'de> for Ready {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.trim() {
            "porta" => Self::Port,
            "termina" => Self::Finished,
            "saudavel" => Self::Healthy,
            "aberto" => Self::Opened,
            address if address.starts_with('/') || address.starts_with("http://") => {
                Self::Address(address.to_owned())
            }
            other => {
                return Err(serde::de::Error::custom(format!(
                    "pronto: {other:?} não é porta, termina, saudavel, aberto, um caminho (/…) \
                     nem um endereço http://"
                )));
            }
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    #[serde(rename = "nome")]
    pub name: String,
    #[serde(default, rename = "tipo")]
    pub kind: ServiceKind,
    /// Relative to the project folder; empty for the project folder itself.
    #[serde(default, rename = "pasta", skip_serializing_if = "String::is_empty")]
    pub folder: String,
    #[serde(rename = "comando")]
    pub command: String,
    #[serde(default, rename = "porta", skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, rename = "depois_de", skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    #[serde(default, rename = "pronto")]
    pub ready: Ready,
    #[serde(default = "default_timeout", rename = "limite_segundos")]
    pub timeout_seconds: u64,
    /// How many times in a row a command that falls after being ready runs again by itself.
    #[serde(default, rename = "reiniciar", skip_serializing_if = "is_zero")]
    pub restarts: u32,
    /// Values may use `{porta}` and `{Serviço.porta}`, as the command may.
    #[serde(
        default,
        rename = "variaveis",
        deserialize_with = "scalars_as_text",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub variables: BTreeMap<String, String>,
    #[serde(
        default,
        rename = "instrucoes",
        skip_serializing_if = "String::is_empty"
    )]
    pub instructions: String,
}

fn is_zero(number: &u32) -> bool {
    *number == 0
}

fn default_timeout() -> u64 {
    DEFAULT_TIMEOUT_SECONDS
}

/// `PORT: 3012` and `DEBUG: true` are natural to write by hand.
fn scalars_as_text<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error> {
    BTreeMap::<String, serde_yaml::Value>::deserialize(deserializer)?
        .into_iter()
        .map(|(key, value)| {
            let text = match value {
                serde_yaml::Value::String(text) => text,
                serde_yaml::Value::Number(number) => number.to_string(),
                serde_yaml::Value::Bool(value) => value.to_string(),
                serde_yaml::Value::Null => String::new(),
                serde_yaml::Value::Sequence(_) | serde_yaml::Value::Mapping(_) => {
                    return Err(serde::de::Error::custom(format!(
                        "variaveis: o valor de {key} precisa ser um texto (ponha entre aspas)"
                    )));
                }
            };
            Ok((key, text))
        })
        .collect()
}

impl Default for Service {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: ServiceKind::default(),
            folder: String::new(),
            command: String::new(),
            port: None,
            after: Vec::new(),
            ready: Ready::default(),
            timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            restarts: 0,
            variables: BTreeMap::new(),
            instructions: String::new(),
        }
    }
}

/// Resolves `..` in the text of the path: a shell given `a/../b` shows it that way.
fn without_parent_steps(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                clean.pop();
            }
            Component::CurDir => {}
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => clean.push(part),
        }
    }
    clean
}

fn port_token(service: &str) -> String {
    format!("{{{service}.porta}}")
}

impl Service {
    fn templates(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.command.as_str()).chain(self.variables.values().map(String::as_str))
    }

    /// Whether changing the port reaches the program, instead of only the readiness check.
    pub fn uses_own_port(&self) -> bool {
        self.templates().any(|text| text.contains(OWN_PORT))
    }

    pub fn uses_port_of(&self, service: &str) -> bool {
        let token = port_token(service);
        self.templates().any(|text| text.contains(&token))
    }

    /// Variables that carry the port of `service`.
    pub fn variables_with_port_of(&self, service: &str) -> Vec<&str> {
        let token = port_token(service);
        self.variables
            .iter()
            .filter(|(_, value)| value.contains(&token))
            .map(|(name, _)| name.as_str())
            .collect()
    }

    fn fill(&self, text: &str, ports: &Ports) -> String {
        let mut text = text.to_owned();
        if let Some(port) = ports.get(&self.name) {
            text = text.replace(OWN_PORT, &port.to_string());
        }
        for (name, port) in ports {
            text = text.replace(&port_token(name), &port.to_string());
        }
        text
    }

    pub fn command_line(&self, ports: &Ports) -> String {
        self.fill(self.command.trim(), ports)
    }

    pub fn environment_variables(&self, ports: &Ports) -> BTreeMap<String, String> {
        self.variables
            .iter()
            .map(|(name, value)| (name.clone(), self.fill(value, ports)))
            .collect()
    }

    pub fn working_folder(&self, project: &Path) -> PathBuf {
        match self.folder.trim() {
            "" | "." => project.to_path_buf(),
            folder => without_parent_steps(&project.join(folder)),
        }
    }

    /// How the service behaves once started. A command that leaves containers running and ends is
    /// a container, whatever type was written for it.
    pub fn runs_as(&self) -> ServiceKind {
        match self.kind {
            ServiceKind::Command if leaves_containers(&self.command) => ServiceKind::Container,
            kind => kind,
        }
    }

    /// Existing containers the command starts by name, as in `docker start banco`.
    pub fn containers(&self) -> Vec<&str> {
        started_containers(&self.command)
    }

    /// Equal for two services exactly when they run the same thing the same way.
    pub fn runs_like(&self, other: &Self) -> bool {
        self.name == other.name
            && self.kind == other.kind
            && self.folder == other.folder
            && self.command == other.command
            && self.variables == other.variables
    }

    /// URL to open or check, when the service has one.
    pub fn address(&self, ports: &Ports) -> Option<String> {
        let port = ports.get(&self.name);
        match &self.ready {
            Ready::Address(address) if address.starts_with('/') => {
                port.map(|port| format!("http://localhost:{port}{address}"))
            }
            Ready::Address(address) => Some(self.fill(address, ports)),
            Ready::Port | Ready::Finished | Ready::Healthy | Ready::Opened => None,
        }
    }
}

impl Environment {
    pub fn service(&self, name: &str) -> Option<&Service> {
        self.services.iter().find(|service| service.name == name)
    }

    /// Renames the service at `index` and whatever refers to it. References can't follow an empty
    /// or repeated name: then it returns the name they keep, to pass as `referred` next time.
    #[must_use]
    pub fn rename_service(
        &mut self,
        index: usize,
        name: &str,
        referred: Option<String>,
    ) -> Option<String> {
        let repeated = self
            .services
            .iter()
            .enumerate()
            .any(|(other, service)| other != index && service.name == name);
        let service = self.services.get_mut(index)?;
        let current = std::mem::replace(&mut service.name, name.to_owned());
        let old = referred.unwrap_or(current);
        if old == name {
            return None;
        }
        if name.is_empty() || repeated {
            return Some(old);
        }
        if old.is_empty() {
            return None;
        }
        let (from, to) = (port_token(&old), port_token(name));
        for service in &mut self.services {
            for after in &mut service.after {
                if *after == old {
                    *after = name.to_owned();
                }
            }
            service.command = service.command.replace(&from, &to);
            for value in service.variables.values_mut() {
                *value = value.replace(&from, &to);
            }
        }
        None
    }

    /// Saved ports, with `overrides` on top.
    pub fn ports(&self, overrides: &Ports) -> Ports {
        self.services
            .iter()
            .filter_map(|service| {
                let port = overrides.get(&service.name).copied().or(service.port)?;
                Some((service.name.clone(), port))
            })
            .collect()
    }

    /// Services that must restart when the port of `service` changes, with the variables that
    /// carry it.
    pub fn port_dependents(&self, service: &str) -> Vec<(&str, Vec<&str>)> {
        self.services
            .iter()
            .filter(|other| other.name != service && other.uses_port_of(service))
            .map(|other| (other.name.as_str(), other.variables_with_port_of(service)))
            .collect()
    }

    /// Services in the order they start. Those that don't wait for each other keep the order of
    /// the file.
    pub fn start_order(&self) -> Result<Vec<&Service>> {
        let mut started = HashSet::new();
        let mut order = Vec::with_capacity(self.services.len());
        while order.len() < self.services.len() {
            let Some(next) = self.services.iter().find(|service| {
                !started.contains(service.name.as_str())
                    && service
                        .after
                        .iter()
                        .all(|name| started.contains(name.as_str()))
            }) else {
                let waiting: Vec<&str> = self
                    .services
                    .iter()
                    .map(|service| service.name.as_str())
                    .filter(|name| !started.contains(name))
                    .collect();
                bail!(
                    "a ordem não fecha: {} esperam uns aos outros",
                    waiting.join(", ")
                );
            };
            started.insert(next.name.as_str());
            order.push(next);
        }
        Ok(order)
    }

    /// The first problem that keeps the environment from starting.
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            bail!("dê um nome ao ambiente");
        }
        if self.services.is_empty() {
            bail!("{}: adicione pelo menos um serviço", self.name);
        }
        let mut names = HashSet::new();
        for service in &self.services {
            let name = service.name.as_str();
            if name.trim().is_empty() || name != name.trim() {
                bail!("dê um nome a cada serviço, sem espaços nas pontas");
            }
            if name.contains(['{', '}']) {
                bail!("{name}: o nome não pode ter chaves");
            }
            if !names.insert(name.to_lowercase()) {
                bail!("{name}: há dois serviços com este nome");
            }
            if service.command.trim().is_empty() {
                bail!("{name}: falta o comando");
            }
            if service.command.trim().contains(['\n', '\r']) {
                bail!("{name}: o comando precisa caber em uma linha");
            }
            if service.port == Some(0) {
                bail!("{name}: a porta vai de 1 a 65535");
            }
            if service.timeout_seconds == 0 {
                bail!("{name}: o tempo limite precisa ser maior que zero");
            }
            if service.restarts > MAX_RESTARTS {
                bail!("{name}: reiniciar vai de 0 a {MAX_RESTARTS} vezes");
            }
            if service.restarts > 0 && service.runs_as() != ServiceKind::Command {
                bail!(
                    "{name}: só um comando que fica rodando pode reiniciar sozinho. Num container, \
                     use a opção restart do Docker"
                );
            }
            if service.port.is_none() {
                let needs_port = match &service.ready {
                    Ready::Port => true,
                    Ready::Address(address) => address.starts_with('/'),
                    Ready::Healthy => true,
                    Ready::Finished | Ready::Opened => false,
                };
                if needs_port || service.uses_own_port() {
                    bail!("{name}: informe a porta, ou mude quando fica pronto");
                }
            }
            if service.runs_as() == ServiceKind::Command && service.ready == Ready::Finished {
                bail!("{name}: um comando que termina é do tipo Preparação");
            }
            if let Some(variable) = service
                .variables
                .keys()
                .find(|name| name.trim().is_empty() || name.contains(['=', ' ', '\0']))
            {
                bail!("{name}: variável com nome inválido ({variable:?})");
            }
        }
        let port_reference =
            regex::Regex::new(r"\{([^{}]+)\.porta\}").expect("the pattern is a constant");
        for service in &self.services {
            for name in &service.after {
                if name == &service.name {
                    bail!("{name}: não pode esperar por si mesmo");
                }
                if self.service(name).is_none() {
                    bail!(
                        "{}: espera por {name}, que não está no ambiente",
                        service.name
                    );
                }
            }
            for text in service.templates() {
                for capture in port_reference.captures_iter(text) {
                    let name = &capture[1];
                    if self.service(name).and_then(|other| other.port).is_none() {
                        bail!("{}: usa a porta de {name}, que não existe", service.name);
                    }
                }
            }
        }
        self.start_order().map(|_| ())
    }
}

const SHELL_SYNTAX: [char; 9] = ['"', '\'', ';', '&', '|', '`', '$', '<', '>'];

fn started_containers(command: &str) -> Vec<&str> {
    if command.contains(SHELL_SYNTAX) {
        return Vec::new();
    }
    let mut words = command.split_whitespace().peekable();
    if words.next() != Some("docker") {
        return Vec::new();
    }
    words.next_if_eq(&"container");
    if !matches!(words.next(), Some("start" | "restart")) {
        return Vec::new();
    }
    let names: Vec<&str> = words.collect();
    let is_name = |name: &&str| {
        name.starts_with(|first: char| first.is_ascii_alphanumeric())
            && name
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || "_.-".contains(char))
    };
    // An option such as `--attach` keeps the command open.
    if names.iter().all(is_name) {
        names
    } else {
        Vec::new()
    }
}

fn leaves_containers(command: &str) -> bool {
    if !started_containers(command).is_empty() {
        return true;
    }
    if command.contains(SHELL_SYNTAX) {
        return false;
    }
    let words: Vec<&str> = command.split_whitespace().collect();
    let detached = words
        .iter()
        .any(|word| matches!(*word, "-d" | "-dit" | "-itd" | "--detach" | "--wait"));
    let starts = match words.as_slice() {
        ["docker", "compose", rest @ ..] | ["docker-compose", rest @ ..] => rest.contains(&"up"),
        ["docker", "run", ..] | ["docker", "container", "run", ..] => true,
        _ => false,
    };
    starts && detached
}

/// Arguments for `docker` that stop what a `docker compose … up …` command starts, or `None`
/// for any other command.
pub fn compose_stop_arguments(command: &str) -> Option<Vec<String>> {
    if command.contains(SHELL_SYNTAX) {
        return None;
    }
    let mut words = command.split_whitespace();
    if words.next()? != "docker" || words.next()? != "compose" {
        return None;
    }
    let mut arguments = vec!["compose".to_owned()];
    let mut up_found = false;
    for word in words {
        if !up_found {
            up_found = word == "up";
            arguments.push(if up_found { "stop" } else { word }.to_owned());
        } else if !word.starts_with('-') {
            arguments.push(word.to_owned());
        } else if !matches!(
            word,
            "-d" | "--detach" | "--wait" | "--build" | "--force-recreate" | "--no-deps"
        ) {
            return None;
        }
    }
    up_found.then_some(arguments)
}

/// Services a `docker compose … up …` command names, empty when it starts them all, or `None` for
/// any other command.
pub fn compose_services(command: &str) -> Option<Vec<String>> {
    let arguments = compose_stop_arguments(command)?;
    let stop = arguments.iter().position(|argument| argument == "stop")?;
    Some(arguments[stop + 1..].to_vec())
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
