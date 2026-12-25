# slopus/happy

| Campo | Valor |
|---|---|
| Área | conversa |
| Estrelas | 25192 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript (CLI e servidor), Swift, Kotlin, Rust |
| Windows | parcial: há binários win32 em `packages/happy-cli/tools/archives/`; o app de mesa fica em outro repositório (slopus/happy-desktop, não aberto) |

## O que é
Controle de agentes pelo celular. Um CLI embrulha o `claude`, um servidor retransmite e os apps nativos mostram a sessão, com criptografia de ponta a ponta segundo o README.

## Como funciona
1. O CLI sobe um servidor HTTP em 127.0.0.1 e inicia o `claude --settings` com um hook (`packages/happy-cli/src/claude/utils/startHookServer.ts`).
2. Um leitor acompanha o JSONL da sessão (`packages/happy-cli/src/claude/utils/sessionScanner.ts`).
3. No modo remoto, permissões viram estado da sessão e push (`packages/happy-cli/src/claude/utils/permissionHandler.ts`).

## O que aproveitar no Kikito

### Hook SessionStart para saber qual JSONL é de qual terminal
- **O que a pessoa ganha:** o modo conversa não se perde depois de `/clear`, `/compact`, `--resume` ou fork, mesmo com vários agentes na mesma pasta.
- **Como fizeram:** arquivo de settings temporário por processo, passado em `--settings`, cujo hook manda `session_id` e `transcript_path` para a porta local (`packages/happy-cli/src/claude/utils/generateHookSettings.ts`).
- **Detalhe que importa:** observar arquivos tem corrida com vários processos; o hook dá ligação 1:1. O leitor continua vigiando o arquivo antigo, que ainda pode receber escritas.

### Aviso no celular só quando ninguém está olhando
- **O que a pessoa ganha:** toque no telefone quando o agente pede permissão, pergunta ou termina.
- **Como fizeram:** `packages/happy-server/sources/app/push/pushDispatch.ts` suprime se há cliente com `app-state: active` (`packages/happy-server/sources/app/push/focusTracker.ts`).
- **Detalhe que importa:** na dúvida, envia. Avisar a cada mensagem foi removido por tocar a cada 10 s. O retorno distingue enviado, suprimido, sem aparelho e falhou, para uma pane não passar despercebida.

### Voltar a um ponto da conversa
- **O que a pessoa ganha:** recomeça de uma mensagem antiga sem perder a sessão original.
- **Como fizeram:** copia o JSONL para um UUID novo até o fim do turno escolhido; depois `claude --resume <novo>` (`packages/happy-cli/src/claude/utils/claudeSessionFork.ts`).
- **Detalhe que importa:** arquivo temporário e rename; se o uuid de corte não existir, falha em vez de copiar tudo. Volta só a conversa, não os arquivos.

### Janelas de limite do plano
- **O que a pessoa ganha:** quanto falta das janelas de 5 h e semanal.
- **Como fizeram:** junta `rate_limit_event` e `get_usage` do SDK em `packages/happy-cli/src/claude/utils/usageLimits.ts`.
- **Detalhe que importa:** um vem de 0 a 1 e outro de 0 a 100, com datas em formatos diferentes. Só funciona em sessão conduzida pelo SDK.

## Ressalvas
- No terminal local o CLI não envia push; só no modo remoto (comentário em `focusTracker.ts`). Para o Kikito, o disparo teria de vir de hooks do Claude Code (não confirmado neste projeto).
- O servidor de push próprio está em `packages/happy-push-server/README.md`.
- Não abri os apps Swift e Kotlin (telas de ferramenta, diff e anexos não confirmados).
