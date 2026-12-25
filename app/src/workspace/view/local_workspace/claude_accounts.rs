//! The accounts of Claude Code in the panels that read its conversations.

use std::path::{Path, PathBuf};

use anyhow::Result;
use kikito_conversation::{Account, accounts};
use warpui::Action;
use warpui::elements::{Element, MouseStateHandle, ParentElement, Wrap};

use super::panel_widgets as widgets;
use crate::appearance::Appearance;

const EVERY_ACCOUNT: &str = "Todas as contas";

pub(super) fn find_accounts(default: &Path) -> Vec<Account> {
    match dirs::home_dir() {
        Some(home) => accounts(&home, default),
        None => accounts(default, default),
    }
}

/// Runs `read` for each account. One that fails does not hide the others.
pub(super) fn read_each(
    accounts: &[Account],
    mut read: impl FnMut(&Path) -> Result<()>,
) -> Option<String> {
    let errors: Vec<String> = accounts
        .iter()
        .filter_map(|account| {
            let error = read(&account.claude).err()?;
            Some(if accounts.len() > 1 {
                format!("{}: {error:#}", account.name)
            } else {
                format!("{error:#}")
            })
        })
        .collect();
    (!errors.is_empty()).then(|| errors.join("\n"))
}

pub(super) fn account_name<'a>(accounts: &'a [Account], claude: &Path) -> Option<&'a str> {
    accounts
        .iter()
        .find(|account| account.claude == claude)
        .map(|account| account.name.as_str())
}

/// One button for each account. There is nothing to choose with a single one.
pub(super) fn account_bar<A: Action + Clone>(
    appearance: &Appearance,
    accounts: &[Account],
    selected: Option<&Path>,
    mouse: impl Fn(&str) -> MouseStateHandle,
    action: impl Fn(Option<PathBuf>) -> A,
) -> Option<Box<dyn Element>> {
    if accounts.len() < 2 && selected.is_none() {
        return None;
    }
    let mut bar = Wrap::row().with_spacing(6.).with_run_spacing(6.);
    bar.add_child(widgets::toggle_pill(
        appearance,
        EVERY_ACCOUNT,
        selected.is_none(),
        mouse(""),
        action(None),
    ));
    for account in accounts {
        bar.add_child(widgets::toggle_pill(
            appearance,
            &account.name,
            selected == Some(account.claude.as_path()),
            mouse(&account.claude.to_string_lossy()),
            action(Some(account.claude.clone())),
        ));
    }
    Some(bar.finish())
}
