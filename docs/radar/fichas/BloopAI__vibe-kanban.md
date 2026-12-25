# BloopAI/vibe-kanban

| Campo | Valor |
|---|---|
| Área | agentes |
| Estrelas | 29080 em 2026-12-24 |
| Último push | 2026-12-05 |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | Rust (axum, git2, SQLite) + React; app Tauri |
| Windows | sim: `crates/tauri-app/src/windows_notifications.rs` e ramo Windows em `notification.rs` |

## O que é
Quadro de tarefas onde cada tarefa vira um workspace com worktree e branch próprios, agente rodando, revisão do diff e junção. **O README avisa que o projeto está sendo encerrado**: serve de referência, não de dependência.

## Como funciona
Cria as worktrees (uma por repositório, com rollback se falhar) em `crates/workspace-manager/src/workspace_manager.rs`; roda setup, agente e cleanup como processos monitorados (`crates/local-deployment/src/container.rs`); transmite o diff ao vivo (`crates/services/src/services/diff_stream.rs`); junta por squash (`crates/git/src/lib.rs`).

## O que aproveitar no Kikito

### Worktree que se conserta sozinha
- **O que a pessoa ganha:** não trava em "path already exists" nem em metadado sobrando.
- **Como fizeram:** trava por caminho, verifica pasta E registro no git, limpa (remove, apaga metadado, apaga pasta, prune) e tenta de novo (`crates/worktree-manager/src/worktree_manager.rs`, `ensure_worktree_exists`).
- **Detalhe que importa:** usam o `git` de linha de comando para criar, para herdar sparse-checkout. Arquivos fora do git (`.env`) são copiados por lista (`copy_project_files` em `container.rs`).

### Junção segura
- **O que a pessoa ganha:** "Juntar" não estraga a main.
- **Como fizeram:** `merge_changes` recusa se a base andou, recusa se há algo no índice da base; se a base não está aberta em lugar nenhum, faz o squash só em referências, sem checkout; depois move o branch da tarefa para o commit, para dar continuidade.
- **Detalhe que importa:** com conflito, um diálogo manda ao agente um texto com a operação, até 12 arquivos e `GIT_EDITOR=true` para o rebase não pendurar (`packages/web-core/src/shared/lib/conflicts.ts`, `ResolveConflictsDialog.tsx`).

### Comentários no diff viram uma mensagem ao agente
- **O que a pessoa ganha:** anota várias linhas e envia tudo de uma vez.
- **Como fizeram:** comentários em memória convertidos em Markdown com arquivo, linha, código e texto (`packages/web-core/src/shared/hooks/ReviewProvider.tsx`).

### Mensagem na fila enquanto o agente trabalha
- **O que a pessoa ganha:** escreve o próximo passo sem interromper.
- **Como fizeram:** uma por sessão, a nova substitui a anterior (`crates/services/src/services/queued_message.rs`).
- **Detalhe que importa:** se o agente falhou ou foi morto, a mensagem é descartada em vez de executada (`container.rs`).

### Limpeza automática
- **O que a pessoa ganha:** o disco não enche de worktrees.
- **Como fizeram:** a cada 30 min apaga worktree parada há 72 h (1 h se arquivada), nunca com processo rodando (`find_expired_for_cleanup` em `crates/db/src/models/workspace.rs`); ao iniciar, remove pastas órfãs; `DISABLE_WORKTREE_CLEANUP` desliga.
- **Detalhe que importa:** não vi salvamento das mudanças não commitadas antes de apagar (não confirmado); ver a solução da Paradev.

## Ressalvas
- Projeto em encerramento (aviso no README).
- O diff omite conteúdo acima de 200 MB acumulados (`diff_stream.rs`).
