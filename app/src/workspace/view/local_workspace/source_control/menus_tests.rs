use super::*;

const DANGER: ColorU = ColorU {
    r: 200,
    g: 0,
    b: 0,
    a: 255,
};

fn branch(name: &str, is_current: bool) -> LocalBranch {
    LocalBranch {
        name: name.to_owned(),
        commit: String::new(),
        upstream: None,
        is_current,
    }
}

fn stash() -> LocalStash {
    LocalStash {
        index: 0,
        message: "meio do caminho".to_owned(),
        created_at: String::new(),
        commit: "c1".to_owned(),
    }
}

fn items_for(target: GitRefTarget) -> Vec<MenuItem<WorkspaceAction>> {
    ref_items(
        &target,
        &[branch("main", true), branch("nova", false)],
        &[stash()],
        false,
        DANGER,
    )
}

fn labels(items: &[MenuItem<WorkspaceAction>]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| item.fields())
        .map(|fields| fields.label())
        .collect()
}

fn last_action(items: &[MenuItem<WorkspaceAction>]) -> &WorkspaceAction {
    items
        .last()
        .and_then(|item| item.fields())
        .and_then(|fields| fields.on_select_action())
        .unwrap()
}

#[test]
fn other_branch_offers_every_row_action_and_deletes_last_with_confirmation() {
    let items = items_for(GitRefTarget::LocalBranch("nova".to_owned()));
    assert_eq!(
        labels(&items),
        [
            "Fazer checkout",
            "Fazer merge na branch atual",
            "Fazer rebase da branch atual sobre esta",
            "Criar branch a partir desta…",
            "Renomear…",
            "Copiar nome",
            "Excluir branch…",
        ]
    );
    assert!(matches!(
        last_action(&items),
        WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::DeleteBranch(name))
            if name == "nova"
    ));
}

#[test]
fn current_branch_cannot_be_checked_out_merged_or_deleted() {
    assert_eq!(
        labels(&items_for(GitRefTarget::LocalBranch("main".to_owned()))),
        ["Criar branch a partir desta…", "Renomear…", "Copiar nome"]
    );
}

#[test]
fn remote_branch_and_stash_delete_last_with_confirmation() {
    let remote = items_for(GitRefTarget::RemoteBranch("origin/nova".to_owned()));
    assert!(matches!(
        last_action(&remote),
        WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::DeleteRemoteBranch(name))
            if name == "origin/nova"
    ));

    let stash = items_for(GitRefTarget::Stash("c1".to_owned()));
    assert_eq!(
        labels(&stash),
        ["Aplicar", "Aplicar e remover (pop)", "Descartar stash…"]
    );
    assert!(matches!(
        last_action(&stash),
        WorkspaceAction::RequestLocalGitConfirmation(GitConfirmation::DropStash { commit, .. })
            if commit == "c1"
    ));
}

#[test]
fn a_branch_or_stash_that_is_gone_has_no_menu() {
    assert!(items_for(GitRefTarget::LocalBranch("sumiu".to_owned())).is_empty());
    assert!(items_for(GitRefTarget::Stash("sumiu".to_owned())).is_empty());
}
