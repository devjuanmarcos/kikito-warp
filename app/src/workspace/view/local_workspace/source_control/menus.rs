use std::path::{Path, PathBuf};

use crate::local_git::{LocalBranch, LocalCommit, LocalStash, PendingOperation, RepositoryStatus};
use crate::menu::{MenuItem, MenuItemFields, SubMenu};
use crate::workspace::action::WorkspaceAction;

use super::{GitConfirmation, GitRemoteAction, GitSyncAction};

fn fields(label: impl Into<String>) -> MenuItemFields<WorkspaceAction> {
    MenuItemFields::new(label)
        .with_font_size_override(13.)
        .with_padding_override(4.5, 24.)
}

fn item(
    label: impl Into<String>,
    action: WorkspaceAction,
    disabled: bool,
) -> MenuItem<WorkspaceAction> {
    fields(label)
        .with_on_select_action(action)
        .with_disabled(disabled)
        .into_item()
}

fn submenu(label: &str, items: Vec<MenuItem<WorkspaceAction>>) -> MenuItem<WorkspaceAction> {
    MenuItem::Submenu {
        fields: MenuItemFields::new_submenu(label)
            .with_font_size_override(13.)
            .with_padding_override(4.5, 24.),
        menu: SubMenu::new(items),
    }
}

pub(crate) fn commit_items(
    status: &RepositoryStatus,
    pending: bool,
) -> Vec<MenuItem<WorkspaceAction>> {
    vec![
        item(
            "Commit",
            if status.staged_path_count() > 0 {
                WorkspaceAction::CommitLocalGit
            } else {
                WorkspaceAction::CommitAllLocalGit
            },
            pending,
        ),
        item(
            "Commit (Amend)",
            WorkspaceAction::RequestLocalGitAmend,
            pending || status.head_oid.is_none(),
        ),
        MenuItem::Separator,
        item(
            "Commit & Push",
            WorkspaceAction::CommitAndPushLocalGit,
            pending,
        ),
        item(
            "Commit & Sync",
            WorkspaceAction::CommitAndSyncLocalGit,
            pending,
        ),
    ]
}

pub(crate) fn repository_items(
    status: &RepositoryStatus,
    branches: &[LocalBranch],
    stashes: &[LocalStash],
    remotes: &[String],
    history: &[LocalCommit],
    pending: bool,
    operation: Option<PendingOperation>,
) -> Vec<MenuItem<WorkspaceAction>> {
    let has_commit = status.head_oid.is_some();
    let mut commits = commit_items(status, pending);
    commits.extend([
        MenuItem::Separator,
        item(
            "Undo Last Commit",
            WorkspaceAction::RequestUndoLocalGitCommit,
            pending || !has_commit,
        ),
        item(
            "Revert Last Commit…",
            WorkspaceAction::RequestRevertLocalGitCommit,
            pending || !has_commit,
        ),
    ]);
    if operation.is_some() {
        commits.push(item(
            "Continue",
            WorkspaceAction::ContinueLocalGitPending,
            pending,
        ));
        commits.push(item("Abort", WorkspaceAction::AbortLocalGitMerge, pending));
    }
    let changes = vec![
        item(
            "Stage All Changes",
            WorkspaceAction::StageAllLocalGit,
            pending || status.unstaged.is_empty() && status.untracked.is_empty(),
        ),
        item(
            "Unstage All Changes",
            WorkspaceAction::UnstageAllLocalGit,
            pending || status.staged_path_count() == 0,
        ),
        item(
            "Discard All Changes…",
            WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::DiscardAll),
            pending || status.discardable_paths(true).is_empty(),
        ),
    ];
    let sync = vec![
        item(
            "Pull",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Pull),
            pending,
        ),
        item(
            "Pull (Rebase)",
            WorkspaceAction::RunLocalGitSync(GitSyncAction::PullRebase),
            pending,
        ),
        item(
            "Push",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Push),
            pending,
        ),
        item(
            "Push (Force)…",
            WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::ForcePush),
            pending,
        ),
        MenuItem::Separator,
        item(
            "Fetch",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Fetch),
            pending,
        ),
        item(
            "Fetch (Prune)",
            WorkspaceAction::RunLocalGitSync(GitSyncAction::FetchPrune),
            pending,
        ),
        item(
            "Fetch From All Remotes",
            WorkspaceAction::RunLocalGitSync(GitSyncAction::FetchAll),
            pending,
        ),
        item(
            "Push Tags",
            WorkspaceAction::RunLocalGitSync(GitSyncAction::PushTags),
            pending,
        ),
    ];
    let mut branch_items = vec![item(
        "Create Branch…",
        WorkspaceAction::OpenLocalGitCreateBranch("HEAD".to_owned()),
        pending,
    )];
    let mut checkout = Vec::new();
    let mut merge = Vec::new();
    let mut rebase = Vec::new();
    let mut remove = Vec::new();
    for branch in branches {
        checkout.push(item(
            &branch.name,
            WorkspaceAction::CheckoutLocalGitBranch(branch.name.clone()),
            pending || branch.is_current,
        ));
        merge.push(item(
            &branch.name,
            WorkspaceAction::MergeLocalGitBranch(branch.name.clone()),
            pending || branch.is_current,
        ));
        rebase.push(item(
            &branch.name,
            WorkspaceAction::RebaseLocalGitOnto(branch.name.clone()),
            pending || branch.is_current,
        ));
        remove.push(item(
            &branch.name,
            WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::DeleteBranch(
                branch.name.clone(),
            )),
            pending || branch.is_current,
        ));
        if branch.is_current {
            branch_items.push(item(
                "Rename Branch…",
                WorkspaceAction::OpenLocalGitRenameBranch(branch.name.clone()),
                pending,
            ));
        }
    }
    if !branches.is_empty() {
        branch_items.extend([
            submenu("Checkout to…", checkout),
            submenu("Merge…", merge),
            submenu("Rebase…", rebase),
            submenu("Delete Branch…", remove),
        ]);
    }
    let mut remote_items = vec![item(
        "Add Remote…",
        WorkspaceAction::OpenLocalGitRemoteForm,
        pending,
    )];
    if !remotes.is_empty() {
        remote_items.push(submenu(
            "Remove Remote…",
            remotes
                .iter()
                .map(|remote| {
                    item(
                        remote,
                        WorkspaceAction::RequestLocalGitConfirmation(
                            GitConfirmation::RemoveRemote(remote.clone()),
                        ),
                        pending,
                    )
                })
                .collect(),
        ));
    }
    let mut stash_items = vec![
        item(
            "Stash",
            WorkspaceAction::StashLocalGit {
                include_untracked: false,
            },
            pending,
        ),
        item(
            "Stash (Include Untracked)",
            WorkspaceAction::StashLocalGit {
                include_untracked: true,
            },
            pending,
        ),
    ];
    if let Some(latest) = stashes.first() {
        stash_items.extend([
            MenuItem::Separator,
            item(
                "Apply Latest Stash",
                WorkspaceAction::ApplyLocalGitStash {
                    index: latest.index,
                    pop: false,
                },
                pending,
            ),
            item(
                "Pop Latest Stash",
                WorkspaceAction::ApplyLocalGitStash {
                    index: latest.index,
                    pop: true,
                },
                pending,
            ),
            submenu(
                "Apply Stash…",
                stashes
                    .iter()
                    .map(|stash| {
                        item(
                            &stash.message,
                            WorkspaceAction::ApplyLocalGitStash {
                                index: stash.index,
                                pop: false,
                            },
                            pending,
                        )
                    })
                    .collect(),
            ),
            submenu(
                "Pop Stash…",
                stashes
                    .iter()
                    .map(|stash| {
                        item(
                            &stash.message,
                            WorkspaceAction::ApplyLocalGitStash {
                                index: stash.index,
                                pop: true,
                            },
                            pending,
                        )
                    })
                    .collect(),
            ),
            submenu(
                "Drop Stash…",
                stashes
                    .iter()
                    .map(|stash| {
                        item(
                            &stash.message,
                            WorkspaceAction::RequestLocalGitConfirmation(
                                GitConfirmation::DropStash(stash.index),
                            ),
                            pending,
                        )
                    })
                    .collect(),
            ),
        ]);
    }
    let mut tags = history
        .iter()
        .flat_map(|commit| commit.refs.iter())
        .filter_map(|reference| reference.strip_prefix("tag: "))
        .collect::<Vec<_>>();
    tags.sort_unstable();
    tags.dedup();
    let mut tag_items = vec![item(
        "Create Tag…",
        WorkspaceAction::OpenLocalGitTagForm("HEAD".to_owned()),
        pending || !has_commit,
    )];
    if !tags.is_empty() {
        tag_items.push(submenu(
            "Delete Tag…",
            tags.into_iter()
                .map(|tag| {
                    item(
                        tag,
                        WorkspaceAction::DeleteLocalGitTag(tag.to_owned()),
                        pending,
                    )
                })
                .collect(),
        ));
    }
    tag_items.push(item(
        "Push Tags",
        WorkspaceAction::RunLocalGitSync(GitSyncAction::PushTags),
        pending,
    ));
    vec![
        item(
            "Pull",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Pull),
            pending,
        ),
        item(
            "Push",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Push),
            pending,
        ),
        item(
            "Fetch",
            WorkspaceAction::RunLocalGitRemote(GitRemoteAction::Fetch),
            pending,
        ),
        MenuItem::Separator,
        submenu("Commit", commits),
        submenu("Changes", changes),
        submenu("Pull, Push", sync),
        submenu("Branch", branch_items),
        submenu("Remote", remote_items),
        submenu("Stash", stash_items),
        submenu("Tags", tag_items),
    ]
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
        items.push(item(
            "Abrir no GitHub",
            WorkspaceAction::OpenLocalGitCommitOnGitHub(hash.clone()),
            false,
        ));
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
            checkout.push(item(
                tag,
                WorkspaceAction::CheckoutLocalGitCommit(hash.clone()),
                pending,
            ));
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
        delete.push(item(
            reference,
            WorkspaceAction::RequestLocalGitConfirmation(confirmation),
            pending || current,
        ));
    }
    if !checkout.is_empty() {
        items.push(submenu("Checkout", checkout));
    }
    items.push(item(
        "Checkout (Detached)",
        WorkspaceAction::CheckoutLocalGitCommit(hash.clone()),
        pending,
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        "Criar branch…",
        WorkspaceAction::OpenLocalGitCreateBranch(hash.clone()),
        pending,
    ));
    if !delete.is_empty() {
        items.push(submenu("Excluir branch", delete));
    }
    items.push(MenuItem::Separator);
    items.push(item(
        "Criar tag…",
        WorkspaceAction::OpenLocalGitTagForm(hash.clone()),
        pending,
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        "Cherry Pick",
        WorkspaceAction::CherryPickLocalGitCommit(hash.clone()),
        pending,
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        "Copiar hash do commit",
        WorkspaceAction::CopyLocalGitText(hash.clone()),
        false,
    ));
    items.push(item(
        "Copiar mensagem do commit",
        WorkspaceAction::CopyLocalGitCommitMessage(hash.clone()),
        false,
    ));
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
        item(
            "Abrir alterações",
            WorkspaceAction::OpenLocalGitDiff {
                path: path.to_owned(),
                staged,
                untracked,
            },
            false,
        ),
        item(
            "Abrir arquivo",
            WorkspaceAction::OpenLocalGitFile(absolute.to_string_lossy().into_owned()),
            false,
        ),
        MenuItem::Separator,
    ];
    if !staged {
        items.push(item(
            "Descartar alterações…",
            WorkspaceAction::RequestDiscardLocalGitPath {
                path: path.to_owned(),
                untracked,
            },
            pending,
        ));
    }
    items.push(item(
        if staged {
            "Retirar da preparação"
        } else {
            "Preparar alterações"
        },
        if staged {
            WorkspaceAction::UnstageLocalGitPath(path.to_owned())
        } else {
            WorkspaceAction::StageLocalGitPath(path.to_owned())
        },
        pending,
    ));
    items.push(item(
        "Adicionar ao .gitignore",
        WorkspaceAction::IgnoreLocalGitPath(path.to_owned()),
        pending,
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        "Revelar no Explorador de Arquivos",
        WorkspaceAction::OpenInExplorer {
            path: absolute.clone(),
        },
        false,
    ));
    items.push(MenuItem::Separator);
    items.push(item(
        "Copiar caminho",
        WorkspaceAction::CopyLocalGitText(absolute.to_string_lossy().into_owned()),
        false,
    ));
    items.push(item(
        "Copiar caminho relativo",
        WorkspaceAction::CopyLocalGitText(
            Path::new(path)
                .components()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned(),
        ),
        false,
    ));
    items
}
