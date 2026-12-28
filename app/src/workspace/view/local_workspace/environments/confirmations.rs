//! Commands waiting for the user to agree with them, and the requests the user refused.

use kikito_environments::Environment;

use super::EnvironmentKey;

#[derive(Default)]
pub(super) struct Confirmations {
    waiting: Vec<(EnvironmentKey, Environment)>,
    refused: Vec<EnvironmentKey>,
}

impl Confirmations {
    /// The commands on screen, which stay the same until the user answers.
    pub(super) fn shown(&self, key: &EnvironmentKey) -> Option<&Environment> {
        self.waiting
            .iter()
            .find(|(waiting, _)| waiting == key)
            .map(|(_, environment)| environment)
    }

    /// An agent that asks again must not swap the commands under the user's eyes.
    pub(super) fn ask(&mut self, key: &EnvironmentKey, environment: Environment) {
        self.refused.retain(|refused| refused != key);
        if self.shown(key).is_none() {
            self.waiting.push((key.clone(), environment));
        }
    }

    /// Ends the request and forgets an earlier refusal.
    pub(super) fn take(&mut self, key: &EnvironmentKey) -> Option<Environment> {
        self.refused.retain(|refused| refused != key);
        let index = self
            .waiting
            .iter()
            .position(|(waiting, _)| waiting == key)?;
        Some(self.waiting.remove(index).1)
    }

    pub(super) fn refuse(&mut self, key: &EnvironmentKey) {
        if self.take(key).is_some() {
            self.refused.push(key.clone());
        }
    }

    pub(super) fn was_refused(&self, key: &EnvironmentKey) -> bool {
        self.refused.contains(key)
    }
}

/// Tells an agent why an environment is stopped, when the state alone would mislead it.
pub(super) fn stopped_note(refused: bool, trusted: bool, outside: &[&str]) -> Option<String> {
    let mut notes = Vec::new();
    if refused {
        notes.push(
            "O usuário cancelou o pedido de confiança. Fale com ele antes de pedir de novo."
                .to_owned(),
        );
    } else if !trusted {
        notes.push(
            "O usuário ainda não confiou nos comandos e não há pedido aberto. ambientes_start \
             abre um."
                .to_owned(),
        );
    }
    if !outside.is_empty() {
        notes.push(format!(
            "O Kikito não iniciou este ambiente, mas já há containers dele rodando: {}.",
            outside.join(", ")
        ));
    }
    (!notes.is_empty()).then(|| notes.join(" "))
}

#[cfg(test)]
#[path = "confirmations_tests.rs"]
mod tests;
