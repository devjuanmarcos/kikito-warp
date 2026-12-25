# zhukunpenglinyutong/desktop-cc-gui

| Campo | Valor |
|---|---|
| Área | conversa |
| Estrelas | 4681 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | Tauri (Rust), React, SQLite |
| Windows | sim: o README lista instalador Windows x64 `-setup.exe` |

## O que é
Cliente de mesa para vários motores (Claude Code, Codex, Gemini e outros). O backend em Rust indexa o histórico, calcula uso e cria ramos de conversa; é o lote mais fácil de portar para o Kikito.

## Como funciona
1. Sessões são descobertas e registradas em SQLite (`src-tauri/src/history/claude_sessions.rs`).
2. Um passe em segundo plano indexa o texto das mensagens (`src-tauri/src/history/search.rs`).
3. Um leitor incremental soma o uso por modelo e projeto (`src-tauri/src/usage_stats/scan.rs`).

## O que aproveitar no Kikito

### Busca com índice FTS5 que acha português e chinês
- **O que a pessoa ganha:** busca instantânea em milhares de mensagens, por pedaço de palavra.
- **Como fizeram:** FTS5 com tokenizador `trigram`, índice mantido por gatilhos e reindexando só arquivos com tamanho ou data diferentes (`src-tauri/src/history/search.rs`).
- **Detalhe que importa:** termo com menos de 3 letras some silenciosamente no FTS5; nesse caso cai para `LIKE`. Falha de parse recebe carimbo para não repetir a cada passe.

### Uso e custo lidos do disco, sem contar em dobro
- **O que a pessoa ganha:** tokens e dólares por projeto, sessão, modelo e dia.
- **Como fizeram:** `src-tauri/src/usage_stats/parsers/claude.rs` usa `message.id` + `requestId` como chave; preços da tabela do LiteLLM embutida em `src-tauri/src/usage_stats/pricing.rs`.
- **Detalhe que importa:** o Claude grava uma resposta em várias linhas com o mesmo `usage`, e resume ou fork copiam linhas. Inclui subagentes; ignora `<synthetic>`; modelo sem preço fica sem custo, não zero. O leitor guarda o ponto lido e refaz se o arquivo encolher ou o começo mudar (`src-tauri/src/usage_stats/scan.rs`).

### Limites do plano com consentimento
- **O que a pessoa ganha:** janelas de 5 h e semanal, inclusive para sessão de terminal, sem gastar tokens.
- **Como fizeram:** `GET /api/oauth/usage` com o login do Claude Code (`src-tauri/src/usage_limits/claude.rs`), só após aceite explícito (`src-tauri/src/usage_limits/consent.rs`), com cache de 60 s e recuo em 429 (`src-tauri/src/usage_limits/store.rs`).
- **Detalhe que importa:** ler credencial de outro programa é o que antivírus corporativo marca; o cache em disco não guarda segredo. Endpoint interno, pode mudar.

### Ramo de conversa a partir de um turno
- **O que a pessoa ganha:** testa outra abordagem com o mesmo contexto; a original não muda.
- **Como fizeram:** corta o transcrito antes da próxima mensagem do usuário, reescreve o `sessionId` em cada linha e grava `<uuid>.jsonl` (`src-tauri/src/engine/fork/mod.rs`, `src-tauri/src/engine/fork/landing.rs`).
- **Detalhe que importa:** o `--resume` localiza pelo nome do arquivo, que precisa ser UUID válido; copiar o prefixo inteiro (com `attachment` e `system`) evita `parentUuid` solto. Testes com o CLI real em `docs/design/session-fork-conversation.zh-CN.md`.

### Fila de mensagens e pergunta no lugar da caixa de texto
- **O que a pessoa ganha:** escreve os próximos pedidos enquanto o agente trabalha; reordena, apaga ou envia já.
- **Como fizeram:** `src/components/application/ai-chat/message-queue.tsx`; a pergunta do `AskUserQuestion` cobre a caixa (`src/features/chat/components/QuestionDock.tsx`).
- **Detalhe que importa:** "enviar agora" interrompe o turno em andamento.

## Ressalvas
- Copiar `claude --resume <uuid>` sem `cd` é proposital (`src/features/chat/claude-resume-command.ts`): o nome da pasta nunca entra no comando.
- Fork e rewind não restauram arquivos.
- A captura de permissões depende do protocolo de controle do CLI conduzido pelo app (não se aplica a sessão de terminal; não aprofundei).
