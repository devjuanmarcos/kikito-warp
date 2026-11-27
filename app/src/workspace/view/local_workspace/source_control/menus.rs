use std::path::{Path, PathBuf};

use crate::local_git::{LocalBranch, LocalCommit};
use crate::menu::{MenuItem, MenuItemFields, SubMenu};
use crate::workspace::action::WorkspaceAction;

use super::GitConfirmation;

fn fields(label: impl Into<String>) -> MenuItemFields<WorkspaceAction> {
    MenuItemFields::new(label)
        .with_font_size_override(13.)
        .with_padding_override(4.5, 24.)
}

fn item(label: impl Into<String>, action: WorkspaceAction, disabled: bool) -> MenuItem<WorkspaceAction> {
    fields(label).with_on_select_action(action).with_disabled(disabled).into_item()
}

fn submenu(label: &str, items: Vec<MenuItem<WorkspaceAction>>) -> MenuItem<WorkspaceAction> {
    MenuItem::Submenu {
        fields: MenuItemFields::new_submenu(label)
            .with_font_size_override(13.)
            .with_padding_override(4.5, 24.),
        menu: SubMenu::new(items),
    }
}

pub(crate) fn history_items(
    commit: &LocalCommit,
    branches: &[LocalBranch],
    has_remote: bool,
    pending: bool,
) -> Vec<MenuItem<WorkspaceAction>> {
    let mut items = Vec::new();
    let hash = &commit.hash;
    if has_remote {
        items.push(item("Abrir no GitHub", WorkspaceAction::OpenLocalGitCommitOnGitHub(hash.clone()), false));
        items.push(MenuItem::Separator);
    }
    let mut checkout = Vec::new();
    let mut delete = Vec::new();
    for reference in &commit.refs {
        if reference == "HEAD" || reference.ends_with("/HEAD") {
            continue;
        }
        let reference = reference.strip_prefix("HEAD -> ").unwrap_or(reference);
        if let Some(tag) = reference.strip_prefix("tag: ") {
            checkout.push(item(tag, WorkspaceAction::CheckoutLocalGitCommit(hash.clone()), pending));
            continue;
        }
        let branch = branches.iter().find(|branch| branch.name == reference);
        let current = branch.is_some_and(|branch| branch.is_current);
        let action = if branch.is_some() {
            WorkspaceAction::CheckoutLocalGitBranch(reference.to_owned())
        } else {
            WorkspaceAction::CheckoutRemoteLocalGitBranch(reference.to_owned())
        };
        checkout.push(item(reference, action, pending || current));
        let confirmation = if branch.is_some() {
            GitConfirmation::DeleteBranch(reference.to_owned())
        } else {
            GitConfirmation::DeleteRemoteBranch(reference.to_owned())
        };
        delete.push(item(reference, WorkspaceAction::RequestLocalGitConfirmation(confirmation), pending || current));
    }
    if !checkout.is_empty() {
        items.push(submenu("Checkout", checkout));
    }
    items.push(item("Checkout (Detached)", WorkspaceAction::CheckoutLocalGitCommit(hash.clone()), pending));
    items.push(MenuItem::Separator);
    items.push(item("Criar branch…", WorkspaceAction::OpenLocalGitCreateBranch(hash.clone()), pending));
    if !delete.is_empty() {
        items.push(submenu("Excluir branch", delete));
    }
    items.push(MenuItem::Separator);
    items.push(item("Criar tag…", WorkspaceAction::OpenLocalGitTagForm(hash.clone()), pending));
    items.push(MenuItem::Separator);
    items.push(item("Cherry Pick", WorkspaceAction::CherryPickLocalGitCommit(hash.clone()), pending));
    items.push(MenuItem::Separator);
    items.push(item("Copiar hash do commit", WorkspaceAction::CopyLocalGitText(hash.clone()), false));
    items.push(item("Copiar mensagem do commit", WorkspaceAction::CopyLocalGitText(commit.subject.clone()), false));
    items
}

pub(crate) fn file_items(
    repository: &Path,
    path: &str,
    staged: bool,
    untracked: bool,
    pending: bool,
) -> Vec<MenuItem<WorkspaceAction>> {
    let absolute = repository.join(path).components().collect::<PathBuf>();
    let mut items = vec![
        item("Abrir alterações", WorkspaceAction::OpenLocalGitDiff { path: path.to_owned(), staged, untracked }, false),
        item("Abrir arquivo", WorkspaceAction::OpenLocalGitFile(absolute.to_string_lossy().into_owned()), false),
        MenuItem::Separator,
    ];
    if !staged {
        items.push(item("Descartar alterações…", WorkspaceAction::RequestDiscardLocalGitPath { path: path.to_owned(), untracked }, pending));
    }
    items.push(item(
        if staged { "Retirar da preparação" } else { "Preparar alterações" },
        if staged { WorkspaceAction::UnstageLocalGitPath(path.to_owned()) } else { WorkspaceAction::StageLocalGitPath(path.to_owned()) },
        pending,
    ));
    items.push(item("Adicionar ao .gitignore", WorkspaceAction::IgnoreLocalGitPath(path.to_owned()), pending));
    items.push(MenuItem::Separator);
    items.push(item("Revelar no Explorador de Arquivos", WorkspaceAction::OpenInExplorer { path: absolute.clone() }, false));
    items.push(MenuItem::Separator);
    items.push(item("Copiar caminho", WorkspaceAction::CopyLocalGitText(absolute.to_string_lossy().into_owned()), false));
    items.push(item("Copiar caminho relativo", WorkspaceAction::CopyLocalGitText(Path::new(path).components().collect::<PathBuf>().to_string_lossy().into_owned()), false));
    items
}
