//! Ends what already runs a service, so that it can run again where its output is seen.

use std::collections::HashMap;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Result, bail};
use instant::Instant;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Written in the environment of the terminal of each service, and so of all it runs.
const MARK: &str = "KIKITO_SERVICE";
/// Programs that start a server and stay as its parent. An editor or a shell is not one of them:
/// ending it would lose more than the server.
const RUNNERS: [&str; 16] = [
    "air", "bun", "cargo", "deno", "dotnet", "go", "gradle", "java", "node", "npm", "php", "pnpm",
    "python", "ruby", "uv", "yarn",
];
const END_TIMEOUT: Duration = Duration::from_secs(3);

/// The variable that tells a later Kikito that this one runs the service `name` in `folder`.
pub fn service_mark(name: &str, folder: &Path) -> (String, String) {
    let value = format!("{}|{}", std::process::id(), identity(name, folder));
    (MARK.to_owned(), value)
}

fn identity(name: &str, folder: &Path) -> String {
    format!("{name}|{}", folder.display())
}

/// Ends the process `pid` if it is what remained of the service `name` after the Kikito that ran it
/// closed without ending it. Tells whether it was.
pub fn end_leftover(pid: u32, name: &str, folder: &Path) -> bool {
    let mut system = System::new();
    let processes = Processes::read(&mut system);
    read_marks(&mut system, processes.line(pid));
    let service = identity(name, folder);
    let Some(leftover) = processes.leftover(pid, &service, |pid| mark(&system, pid)) else {
        return false;
    };
    let mut ending = processes.below(leftover.command);
    ending.push(leftover.shell);
    end(&system, &ending).is_ok()
}

/// Ends what remained of the service `name`, which has no port to be found by. Tells whether
/// something did.
pub fn end_portless_leftovers(name: &str, folder: &Path) -> Result<bool> {
    let mut system = System::new();
    let processes = Processes::read(&mut system);
    let orphans = processes.orphans();
    read_marks(&mut system, orphans.clone());
    let service = identity(name, folder);
    let ending = processes.portless_leftovers(&orphans, &service, |pid| mark(&system, pid));
    if ending.is_empty() {
        return Ok(false);
    }
    end(&system, &ending)?;
    Ok(true)
}

fn read_marks(system: &mut System, pids: Vec<u32>) {
    let pids: Vec<Pid> = pids.into_iter().map(Pid::from_u32).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        false,
        ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
    );
}

fn mark(system: &System, pid: u32) -> Option<Mark> {
    let process = system.process(Pid::from_u32(pid))?;
    let (_, value) = process
        .environ()
        .iter()
        .filter_map(|variable| variable.to_str()?.split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case(MARK))?;
    Mark::parse(value)
}

/// Ends the process `pid`, what it started and the tool that would start it again. Does nothing if
/// it is no longer `program`.
pub fn end_program(pid: u32, program: &str) -> Result<()> {
    let mut system = System::new();
    let processes = Processes::read(&mut system);
    if processes
        .0
        .get(&pid)
        .is_none_or(|known| known.name != program)
    {
        return Ok(());
    }
    end(&system, &processes.below(processes.first_runner(pid)))
}

fn end(system: &System, ending: &[u32]) -> Result<()> {
    if ending.contains(&std::process::id()) {
        bail!("Não dá para encerrar o próprio Kikito.");
    }
    for pid in ending {
        if let Some(process) = system.process(Pid::from_u32(*pid)) {
            process.kill();
        }
    }
    let pids: Vec<Pid> = ending.iter().copied().map(Pid::from_u32).collect();
    let asked = Instant::now();
    loop {
        let mut now = System::new();
        now.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids),
            true,
            ProcessRefreshKind::nothing(),
        );
        let Some(alive) = pids.iter().find_map(|pid| {
            let before = system.process(*pid)?;
            now.process(*pid)
                .filter(|process| process.start_time() == before.start_time())
        }) else {
            return Ok(());
        };
        if asked.elapsed() > END_TIMEOUT {
            bail!("Não consegui encerrar {}.", alive.name().to_string_lossy());
        }
        sleep(Duration::from_millis(100));
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Mark {
    kikito: u32,
    service: String,
}

impl Mark {
    fn parse(value: &str) -> Option<Self> {
        let (kikito, service) = value.split_once('|')?;
        Some(Self {
            kikito: kikito.parse().ok()?,
            service: service.to_owned(),
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Leftover {
    shell: u32,
    /// What the shell was running.
    command: u32,
}

#[derive(Debug)]
struct Known {
    /// May have ended, and its number may already be of another process.
    parent: Option<u32>,
    started: u64,
    name: String,
}

struct Processes(HashMap<u32, Known>);

impl Processes {
    fn read(system: &mut System) -> Self {
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let known = system
            .processes()
            .iter()
            .map(|(pid, process)| {
                let known = Known {
                    parent: process.parent().map(Pid::as_u32),
                    started: process.start_time(),
                    name: process.name().to_string_lossy().into_owned(),
                };
                (pid.as_u32(), known)
            })
            .collect();
        Self(known)
    }

    fn living_parent(&self, pid: u32) -> Option<u32> {
        let child = self.0.get(&pid)?;
        let parent = child.parent?;
        (self.0.get(&parent)?.started <= child.started).then_some(parent)
    }

    /// `pid`, its parent, the parent of its parent and so on.
    fn line(&self, pid: u32) -> Vec<u32> {
        let mut line = vec![pid];
        while let Some(parent) = line.last().and_then(|last| self.living_parent(*last)) {
            if line.contains(&parent) {
                break;
            }
            line.push(parent);
        }
        line
    }

    /// `root` and everything it started, with `root` first so that it starts nothing else.
    fn below(&self, root: u32) -> Vec<u32> {
        let mut below = vec![root];
        below.extend(
            self.0
                .keys()
                .copied()
                .filter(|pid| *pid != root && self.line(*pid).contains(&root)),
        );
        below
    }

    fn leftover(
        &self,
        pid: u32,
        service: &str,
        mark_of: impl Fn(u32) -> Option<Mark>,
    ) -> Option<Leftover> {
        let mark = mark_of(pid).filter(|mark| mark.service == service)?;
        let marked: Vec<u32> = self
            .line(pid)
            .into_iter()
            .take_while(|pid| mark_of(*pid).as_ref() == Some(&mark))
            .collect();
        let [.., command, shell] = marked.as_slice() else {
            return None;
        };
        let known = self.0.get(shell)?;
        // A program opened from the terminal, such as an editor, also has the mark.
        let is_its_shell = known.parent == Some(mark.kikito);
        (is_its_shell && self.living_parent(*shell).is_none()).then_some(Leftover {
            shell: *shell,
            command: *command,
        })
    }

    /// Processes whose parent has ended.
    fn orphans(&self) -> Vec<u32> {
        self.0
            .iter()
            .filter(|(pid, known)| known.parent.is_some() && self.living_parent(**pid).is_none())
            .map(|(pid, _)| *pid)
            .collect()
    }

    /// The terminals of the service among `orphans`, with the commands that still run in them. Only
    /// runners count: anything else may be a program that the person opened from the terminal.
    fn portless_leftovers(
        &self,
        orphans: &[u32],
        service: &str,
        mark_of: impl Fn(u32) -> Option<Mark>,
    ) -> Vec<u32> {
        let mut ending = Vec::new();
        for shell in orphans {
            let Some(mark) = mark_of(*shell).filter(|mark| mark.service == service) else {
                continue;
            };
            if self.0.get(shell).and_then(|known| known.parent) != Some(mark.kikito) {
                continue;
            }
            let commands: Vec<u32> = self
                .0
                .keys()
                .copied()
                .filter(|pid| self.living_parent(*pid) == Some(*shell) && self.is_runner(*pid))
                .collect();
            if !commands.is_empty() {
                ending.extend(commands.into_iter().flat_map(|command| self.below(command)));
                ending.push(*shell);
            }
        }
        ending
    }

    fn is_runner(&self, pid: u32) -> bool {
        self.0.get(&pid).is_some_and(|known| {
            let name = known.name.to_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            RUNNERS.contains(&name)
        })
    }

    fn first_runner(&self, pid: u32) -> u32 {
        self.line(pid)
            .into_iter()
            .skip(1)
            .take_while(|pid| self.is_runner(*pid))
            .last()
            .unwrap_or(pid)
    }
}

#[cfg(test)]
#[path = "processes_tests.rs"]
mod tests;
