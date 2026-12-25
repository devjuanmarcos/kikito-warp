# ParadevAI/Paradev

| Campo | Valor |
|---|---|
| Área | agentes |
| Estrelas | 17690 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT (`LICENSE.md`, copyright Superset Inc.) · pode adaptar código |
| Stack | TypeScript, Electron, host-service, daemon de PTY |
| Windows | não: README diz que ainda não está disponível |

## O que é
Orquestra vários agentes de linha de comando, cada um em uma worktree. O código ainda usa o nome `superset` em pacotes. Tem planos pagos (automações e nuvem).

## Como funciona
Workspace nasce como worktree, roda o `setup` do projeto em um terminal visível e, depois dele, o agente (`packages/host-service/src/trpc/router/workspace-creation/shared/setup-terminal.ts`). Os terminais vivem fora da janela (`apps/desktop/src/main/terminal-host/terminal-host.ts`, `apps/desktop/src/main/lib/terminal/daemon/daemon-manager.ts`).

## O que aproveitar no Kikito

### Salvar o não commitado antes de apagar a worktree
- **O que a pessoa ganha:** limpar worktree nunca perde trabalho.
- **Como fizeram:** cópia temporária do índice, commit do índice e do diretório de trabalho (com não rastreados), guardado em `refs/paradev/archived/<id>`, sem mexer no índice nem no branch (`packages/host-service/src/runtime/git/save-uncommitted-changes.ts`).
- **Detalhe que importa:** recusa apagar se há submódulo ou repositório aninhado; trata `assume-unchanged`, `skip-worktree` e HEAD solto. A limpeza por retenção mantém o branch e desiste se o salvamento falhar (`packages/host-service/src/runtime/archived-workspace-cleanup/archived-workspace-cleanup.ts`).

### Scripts de setup e desmonte por projeto
- **O que a pessoa ganha:** cada cópia sobe pronta e desce limpa (banco, contêiner).
- **Como fizeram:** `setup`, `teardown`, `run` em arquivo do projeto, com versão local que acrescenta antes ou depois (`packages/host-service/src/runtime/setup/config.ts`). O desmonte roda num PTY escondido com o mesmo ambiente do usuário, limite de tempo, 2 s de tolerância e os últimos 4 KiB de saída no erro (`packages/host-service/src/runtime/teardown/teardown.ts`).
- **Detalhe que importa:** configuração quebrada não bloqueia arquivar.

### Portas por terminal
- **O que a pessoa ganha:** vê qual agente abriu qual porta, com nome.
- **Como fizeram:** pistas na saída ("listening on", "ready on") disparam varredura em 500 ms; varredura periódica de 2,5 s, caindo para 30 s em sessão ociosa; no Windows há ramo com `netstat -ano`; ignora 22, 80 e 443 (`packages/port-scanner/src/port-manager.ts`, `scanner.ts`). Rótulos vêm de `ports.json` (`packages/host-service/src/ports/static-ports.ts`).

### Terminal que sobrevive e volta
- **O que a pessoa ganha:** reabrir o app mostra o mesmo terminal; se o daemon morreu, mostra o histórico.
- **Como fizeram:** reanexa com retrato da tela, modos e cwd; se a sessão se perdeu, "cold restore" a partir do histórico em disco, com limite de bytes (`daemon-manager.ts`, `apps/desktop/src/main/lib/terminal/daemon/history-manager.ts`).

### Achar worktrees criadas por outras ferramentas
- **O que a pessoa ganha:** adota o que o Claude Code ou outro app já criou.
- **Como fizeram:** varre raízes conhecidas na pasta do usuário, com profundidade e teto de 5000 entradas (`packages/host-service/src/projects/external-worktrees/external-worktrees.ts`).

## Ressalvas
- Sem Windows: o desmonte monta `bash -c`, o que precisaria de outro caminho no Kikito.
- O hook de notificação é um script instalado nos agentes, preservando hooks do usuário (`packages/agent-setup/src/notify-hook.ts`, `managed-json-hooks.ts`); o modelo do script e a rota que recebe os eventos não foram lidos (não confirmado).
- Métricas de CPU e memória por workspace existem em `apps/desktop/src/main/lib/resource-metrics/index.ts`; não vi limite de recursos (não confirmado).
