# Matriz da referência instalada

Pacote Git nativo 10.0.0 do VSCode 1.148.0: `resources/app/extensions/git/package.json`.
Extensões: GitLens19.6.1, GitHistory0.6.20, GitGraph1.30.0 e Claude Code.
`when` controla presença, `enablement` controla habilitação. Instalação não prova ativação;
capturas nesta pasta comprovam os menus em execução. Esta matriz descreve o alvo, não entregas aprovadas.

| Superfície | Proprietário | Comandos / comportamento observado | Condições |
|---|---|---|---|
| Arquivo unstaged | Git nativo | openChange, openFile, openHEADFile, stage, clean, ignore, revealInExplorer, revealFileInOS.windows | Provider Git, grupo workingTree; OS explorer requer repo local |
| Arquivo staged | Git nativo | Diff, arquivo, HEAD, unstage, revelar | Grupo index; não repetir Stage/Discard do unstaged |
| Arquivo untracked | Git nativo | Diff, arquivo, Stage, Discard, Ignore, revelar | clean exige !gitFreshRepository; respeitar discardUntrackedChangesToTrash |
| Conflito | Git nativo | Abrir arquivo, stage, revelar, abrir diff inline | Grupo merge; openDiffOnClick/showInlineOpenFileAction |
| Arquivo de worktree | Git nativo | compareWithWorkspace | scmResourceState=worktree, index/workingTree |
| Grupos/pastas | Git nativo | Stage/Unstage selecionados/todos; View Changes/Staged/Untracked; discard coletivo | merge→stageAllMerge; index→unstageAll; workingTree mixed→stageAll/cleanAll, senão Tracked; untracked→stageAllUntracked/cleanAllUntracked |
| Commit | Git nativo + workbench | Open Changes, checkoutDetached, branch, createTag, cherryPick, compareWithRemote, compareWithMergeBase, compareRef, copyCommitId, copyCommitMessage | Sem operação; Remote exige remoto, MergeBase exige base; cópias ocultas em multisseleção |
| Ref | Git nativo | checkout, deleteBranch, deleteTag | Branch só refs/heads ou refs/remotes; tag só refs/tags; sem operação |
| Graph toolbar | Git nativo/workbench | Repository picker, multiref picker All/Auto, Go to Current, fetchAll, pullRef, pushRef/publish, Refresh, More | Push com remoto; Publish sem remoto; ref picker tem busca/checkbox/multisseleção |
| Commit dropdown | Git nativo | Commit, Commit (Amend), separador, Commit & Push, Commit & Sync | Quatro ações comprovadas em execução em vscode-commit-dropdown.png; não confundir com More → Commit |
| More Actions | Git nativo + extensões | Pull, Push, Clone, Checkout, Fetch; submenus Commit, Changes, Pull, Push, Branch, Remote, Stash, Tags; histórico, grafo e showOutput | Captura vscode-repository-more-actions.png; Worktrees não estava visível no card principal desse estado |
| Pull/Push | Git nativo | Sync, Sync Rebase, Pull, Pull Rebase, Pull From, Push, Force, Push To, Push To Force, Fetch, Prune, FetchAll | Sync Rebase idle; Force config.allowForcePush |
| Branch | Git nativo | Merge, Rebase, Create, From, Rename, Delete local/remote, Publish | Operações/refs disponíveis |
| Tags/remotes | Git nativo | Create/Delete/DeleteRemote/PushTags; Add/RemoveRemote | Operações/refs/remotos disponíveis |
| Stash | Git nativo | Stash, Include Untracked, Staged, Apply Latest/Selected, Pop Latest/Selected, Drop/DropAll, View | Stash Staged requer Git>=2.35 |
| Card repo/worktree | Git nativo | close, closeOtherRepositories, openWorktree, openWorktreeInNewWindow, deleteWorktree2 | CloseOthers count>1; worktree somente providerContext=worktree |
| Worktrees submenu | Git nativo | createWorktree, abrir atual/nova janela, excluir | Create em repository; demais em worktree; sem operação |
| Repositories tree | Git nativo | repositories.create/open/openInNewWindow/deleteWorktree, worktreeCopyBranchName/CommitHash/Path | Árvore própria além do card SCM |
| Open Changes with | GitLens | diffWithRevision, diffWithRevisionFrom, externalDiff | GitLens ativo, menus.scmItem.compare; externos exigem confiança/escrita |
| File History | GitLens | openFileHistory, openFileHistoryInGraph:scm, visualizeHistory.file:scm, quickOpenFileHistory | menus.scmItem.history, grupos workingTree/index/merge |
| Arquivo extra | GitLens | stashSave.files:scm, copyPatchToClipboard:scm, openFileOnRemote/From, copiarURL/caminho, Share | menus.scmItem.*, remoto disponível; stash requer confiança/escrita |
| Grupo extra | GitLens | Stash staged/unstaged/all, Compose Commits, Open Changed/Close Unchanged/Open Only Changed, CopyPatch, ShareCloudPatch | menus.scmGroup.*; Compose requer AI allowed |
| Card extra | GitLens | showGraph, visualizeHistory.repo:scm | GitLens ativo, Plus permitido, configs SCM |
| Git: View File History | Git History | git.viewFileHistory | git.enabled e repo aberto; prefixo git não implica nativo |
| Histórico SCM | Git History | git.viewHistory | Integração Inline/MoreActions configurável |
| Arquivo Chat | Claude | claude-vscode.addToChat | !useTerminal e URI file/vscode-remote |
| Merge group | Claude | claude-vscode.resolveMergeConflicts | Mesmo contexto e grupo merge |
| SCM Git Graph | Git Graph | git-graph.view | Inline/MoreActions configurável |
| Commit Chat | Workbench/Copilot, atribuição pendente | Add to Chat, Explain Changes | Presença comprovada, identificar comandos exatos no workbench antes de implementar |
| Repo terminal | Workbench, atribuição pendente | Open in Integrated Terminal | Presença comprovada no menu worktree |

## Fluxos adicionais comprovados

- `vscode-open-second-commit-changes.png`: Open Changes abre aba central de múltiplos diffs,
  com cabeçalho por arquivo recolhível, comparação lado a lado, navegação e alternância de modo.
- `vscode-history-reference-picker.png`: busca, All, Auto, branches com hashes, seleção múltipla e OK.
- `vscode-worktree-source-control.png`: um campo de mensagem/botão por repositório aberto.
- `vscode-bulk-discard-native-dialog.png`: somente rastreados / todos / cancelar quando misto.
- `vscode-untracked-discard-native-dialog.png`: mover para Lixeira, com possibilidade de restauração.
- Hover de commit: autor, tempo relativo e absoluto, mensagem, arquivos/inserções/exclusões,
  refs, hash copiável e link remoto quando disponível. Merges usam estatísticas first-parent.

## Lacunas do candidato atual

Todos os itens sem evidência recente no Kikito permanecem pendentes. Implementação parcial existente
não aprova linhas inteiras desta matriz. Prioridades: descarte integrado validado, painel/cards por repo,
hover, menus completos e seletores, diff central readonly, worktrees e estados/erros corretos.
