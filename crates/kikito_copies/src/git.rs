use std::ffi::OsString;
use std::path::Path;
use std::process::Output;

use anyhow::{Context as _, Result, bail};
use command::blocking::Command;

/// Who signs the commits that keep unsaved work, so saving never depends on the user's setup.
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Kikito Terminal"),
    ("GIT_AUTHOR_EMAIL", "kikito@localhost"),
    ("GIT_COMMITTER_NAME", "Kikito Terminal"),
    ("GIT_COMMITTER_EMAIL", "kikito@localhost"),
];

pub(crate) struct Git<'a> {
    folder: &'a Path,
    environment: Vec<(&'static str, OsString)>,
}

impl<'a> Git<'a> {
    pub(crate) fn at(folder: &'a Path) -> Self {
        Self {
            folder,
            environment: IDENTITY
                .iter()
                .map(|(name, value)| (*name, OsString::from(value)))
                .collect(),
        }
    }

    /// For commits that stay in the project's history, which carry the user's own name.
    pub(crate) fn as_user(folder: &'a Path) -> Self {
        Self {
            folder,
            environment: Vec::new(),
        }
    }

    pub(crate) fn with_index(folder: &'a Path, index: &Path) -> Self {
        let mut git = Self::at(folder);
        git.environment.push(("GIT_INDEX_FILE", index.into()));
        git
    }

    /// Commits get a fixed date, so equal files give equal commits.
    pub(crate) fn at_epoch(mut self) -> Self {
        for name in ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"] {
            self.environment.push((name, "@0 +0000".into()));
        }
        self
    }

    pub(crate) fn text(&self, arguments: &[&str]) -> Result<String> {
        let output = self.output(arguments)?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr);
            let reason = error
                .lines()
                .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
                .or_else(|| error.lines().next())
                .unwrap_or("sem explicação");
            bail!(
                "O Git não conseguiu concluir \"{}\": {reason}",
                arguments.first().copied().unwrap_or_default()
            );
        }
        String::from_utf8(output.stdout).context("O Git respondeu com um nome fora do UTF-8.")
    }

    pub(crate) fn line(&self, arguments: &[&str]) -> Result<String> {
        Ok(self
            .text(arguments)?
            .trim_end_matches(['\r', '\n'])
            .to_owned())
    }

    pub(crate) fn succeeds(&self, arguments: &[&str]) -> Result<bool> {
        Ok(self.output(arguments)?.status.success())
    }

    /// For commands that answer 1 when they only have something to tell; `None` is a failure.
    pub(crate) fn text_unless_failed(&self, arguments: &[&str]) -> Result<Option<String>> {
        let output = self.output(arguments)?;
        if !matches!(output.status.code(), Some(0 | 1)) {
            return Ok(None);
        }
        String::from_utf8(output.stdout)
            .map(Some)
            .context("O Git respondeu com um nome fora do UTF-8.")
    }

    fn output(&self, arguments: &[&str]) -> Result<Output> {
        let mut command = Command::new("git");
        command
            .args(arguments)
            .current_dir(self.folder)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("LANGUAGE", "en")
            .envs(self.environment.iter().map(|(name, value)| (name, value)));
        command
            .output()
            .context("Não foi possível iniciar o Git instalado.")
    }
}
