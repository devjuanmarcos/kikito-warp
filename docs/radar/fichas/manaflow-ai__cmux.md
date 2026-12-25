# manaflow-ai/cmux

| Campo | Valor |
|---|---|
| Área | agentes |
| Estrelas | 29316 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | GPL-3.0-or-later (servidor em BUSL-1.1) · só a ideia |
| Stack | Swift, Ghostty |
| Windows | não: app macOS |

## O que é
Terminal para muitos agentes: abas verticais, avisos, retomada de sessão do agente e busca global.

## Como funciona
Hooks dos agentes chamam a CLI do cmux, que registra avisos por superfície (`CLI/CMUXCLI+ClaudePushNotificationHook.swift`, `Sources/TerminalNotificationStore.swift`). Um retrato da sessão é salvo a cada 8 s (`Sources/SessionPersistence.swift`).

## O que aproveitar no Kikito

### Busca global em tudo que está aberto
- **O que a pessoa ganha:** acha "aquele erro" em qualquer terminal, navegador, markdown ou conversa de agente.
- **Como fizeram:** um índice com um documento por painel (título e conteúdo), atualizado ao abrir a paleta (`Sources/Search/GlobalSearchCoordinator.swift`, `GlobalSearchDocuments.swift`).
- **Detalhe que importa:** painel com agente indexa a transcrição, não o scrollback (TUI polui a busca); texto limitado, guardando o fim.

### Retomar o agente depois de fechar
- **O que a pessoa ganha:** reabre e cada painel volta à sua conversa.
- **Como fizeram:** o retrato guarda scrollback (até 4000 linhas ou 400 mil caracteres, cortando sem partir sequência ANSI) e um vínculo de retomada por painel (`SessionPersistence.swift`).
- **Detalhe que importa:** comando de retomada tem política de aprovação assinada com HMAC, para um arquivo adulterado não executar nada.

### `.worktreeinclude`
- **O que a pessoa ganha:** worktree nova já com `.env` e sem reinstalar dependências.
- **Como fizeram:** arquivo lista o que copiar e o que ligar por link (`node_modules`, `.venv`) (`Packages/macOS/CMUXAgentLaunch/Sources/CMUXAgentLaunch/WorktreeSeed/WorktreeSeedPlanner.swift`, `WorktreeSeedApplier.swift`, `WorktreeSeedPattern.swift`).
- **Detalhe que importa:** nunca sobrescreve o que o git já trouxe, não segue link para fora do repositório, uma falha não para as outras e há teto de diretórios visitados. No Windows, usar junction.

### Hibernar agentes ociosos
- **O que a pessoa ganha:** muitos agentes sem acabar a RAM.
- **Como fizeram:** acima de um máximo de terminais vivos, ou sob pressão de memória, encerra os de atividade mais antiga que têm como ser retomados (`Sources/App/AgentHibernationPlanner.swift`).

### Aviso só quando importa
- **O que a pessoa ganha:** menos ruído.
- **Como fizeram:** política de "terminou o turno" (`whenIdle`, `always`, `never`) com marca de subagente (`Sources/AgentNotificationGate.swift`); o hook não repete aviso se o Claude já pulou por `user_present` ou `config_off`.

## Ressalvas
- GPL: não copiar código.
- As guardas de hibernação (transcrição, processos em segundo plano) e o atalho de "ir ao último não lido" não foram lidos (não confirmado).
