# siteboon/claudecodeui

| Campo | Valor |
|---|---|
| Área | conversa |
| Estrelas | 15120 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | AGPL-3.0 · só a ideia |
| Stack | TypeScript, React, Node, WebSocket, Electron |
| Windows | parcial: ícones de instalador Windows em `package.json` e caminho win32 em `server/modules/providers/services/claude-settings-permissions.service.ts` (não testado) |

## O que é
Interface web e móvel (CloudCLI) para sessões do Claude Code, Codex, Cursor e OpenCode. Lê as sessões que já existem no disco e conduz novas pelo SDK.

## Como funciona
1. O servidor acompanha os transcritos e indexa as sessões (`server/modules/providers/services/sessions-watcher.service.ts`).
2. Cada ferramenta tem uma configuração declarativa de exibição (`src/modules/chat/tools/configs/toolConfigs.ts`).
3. Permissões e perguntas sobem para um painel acima da caixa de texto (`src/modules/chat/composer/PermissionRequestsBanner.tsx`).

## O que aproveitar no Kikito

### Busca no texto de todas as conversas
- **O que a pessoa ganha:** acha "aquela conversa" de qualquer projeto e cai na mensagem certa.
- **Como fizeram:** ripgrep sobre os JSONL, um passe por palavra, em blocos de 40 arquivos com 6 em paralelo, e só depois o parse dos que sobraram, em `server/modules/providers/services/session-conversations-search.service.ts`. Sem índice para manter.
- **Detalhe que importa:** ignora `<system-reminder>`, "Caveat:" e interrupções. O salto procura nos dados, não na tela, e tolera diferença de markdown (`src/modules/chat/utils/searchTargetLocator.ts`).

### Grupos de ferramentas e `+12 -3`
- **O que a pessoa ganha:** 30 leituras seguidas viram uma linha; o tamanho de cada edição aparece sem abrir.
- **Como fizeram:** corridas de 2 ou mais chamadas iguais são agrupadas, mostrando as duas primeiras entradas e "+N" (`src/modules/chat/utils/toolGrouping.ts`, `src/modules/chat/tools/DiffStatsBadge.tsx`).
- **Detalhe que importa:** raciocínio oculto não quebra o grupo; subagente e Workflow nunca entram nele.

### Diff do que o Bash mudou
- **O que a pessoa ganha:** vê arquivos alterados por comando, não só por Edit e Write.
- **Como fizeram:** o Claude Code grava `toolUseResult.bashEditDiff` no transcrito (modos auto e bypass, ou com `bashEditDiffEnabled`), e `src/modules/chat/tools/BashEditDiff.tsx` desenha.
- **Detalhe que importa:** trata o campo como não confiável e respeita as marcas `skipped`, `shared`, `unavailable` e `moreFiles`.

### Contexto usado, lido do fim do arquivo
- **O que a pessoa ganha:** medidor de janela de contexto sem gastar tokens.
- **Como fizeram:** lê só os últimos 4 MB e pega o último `usage` de assistente (entrada + cache lido + cache criado), em `server/modules/providers/services/provider-token-usage.service.ts`.
- **Detalhe que importa:** pular linhas `isSidechain` (subagente) e linhas com uso zerado (`<synthetic>`), senão o contador salta ou zera.

### Regra "sempre permitir" e regras já em vigor
- **O que a pessoa ganha:** libera `Bash(git status:*)` com um clique e entende por que algo passa sem pedir.
- **Como fizeram:** a regra é derivada do comando (`src/modules/chat/utils/chatPermissions.ts`); as regras do usuário e gerenciadas são lidas, sem escrever, em `server/modules/providers/services/claude-settings-permissions.service.ts`.
- **Detalhe que importa:** settings.json no Windows pode ter BOM ou ser UTF-16LE.

### Pergunta paralela sem sujar a conversa
- **O que a pessoa ganha:** pergunta algo sobre a sessão enquanto o agente trabalha.
- **Como fizeram:** fork só leitura (Read, Grep, Glob), sem persistir e sem MCP, em `server/modules/providers/list/claude/claude-side-question.provider.ts`.
- **Detalhe que importa:** gasta tokens; no Kikito só faria sentido como ação explícita.

## Ressalvas
- AGPL: não copiar código.
- As aprovações dependem de o app conduzir a sessão pelo SDK; não servem para uma sessão do terminal.
- Notificações (web push, desktop e webhook, com deduplicação) em `server/modules/notifications/services/notification-orchestrator.service.js`.
- Não abri a fundo anexos e o painel de perguntas além de `server/shared/image-attachments.ts` e `src/modules/chat/tools/InteractiveRenderers/AskUserQuestionPanel.tsx` (trechos).
