//! Commands waiting for the user to agree with them.

use kikito_environments::Environment;

use super::EnvironmentKey;

#[derive(Default)]
pub(super) struct Confirmations(Vec<(EnvironmentKey, Environment)>);

impl Confirmations {
    /// The commands on screen, which stay the same until the user answers.
    pub(super) fn shown(&self, key: &EnvironmentKey) -> Option<&Environment> {
        self.0
            .iter()
            .find(|(waiting, _)| waiting == key)
            .map(|(_, environment)| environment)
    }

    /// Asking again must not swap the commands under the user's eyes.
    pub(super) fn ask(&mut self, key: &EnvironmentKey, environment: Environment) {
        if self.shown(key).is_none() {
            self.0.push((key.clone(), environment));
        }
    }

    pub(super) fn take(&mut self, key: &EnvironmentKey) -> Option<Environment> {
        let index = self.0.iter().position(|(waiting, _)| waiting == key)?;
        Some(self.0.remove(index).1)
    }
}

/// Tells an agent about containers that run although their environment is stopped.
pub(super) fn stopped_note(outside: &[&str]) -> Option<String> {
    (!outside.is_empty()).then(|| {
        format!(
            "O Kikito não iniciou este ambiente, mas já há containers dele rodando: {}.",
            outside.join(", ")
        )
    })
}

#[cfg(test)]
#[path = "confirmations_tests.rs"]
mod tests;
