# ccusage/ccusage

| Campo | Valor |
|---|---|
| Área | projeto |
| Estrelas | 20041 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | Rust (pacote npm com binários) |
| Windows | sim: `packages/ccusage-win32-x64/package.json` |

## O que é
Lê os transcripts locais de agentes de código e calcula tokens e custo por dia, sessão, projeto e bloco de 5 horas. Sem rede obrigatória.

## Como funciona
1. Raízes `~/.config/claude` e `~/.claude`, ou `CLAUDE_CONFIG_DIR` (vários, separados por vírgula); varre `projects/` recursivamente (`rust/adapters/claude/src/paths.rs`).
2. Lê cada linha JSONL, pula as inválidas, tira `message.usage` (`rust/adapters/claude/src/daily/record.rs`, `rust/adapters/claude/src/usage_wire.rs`).
3. Remove repetições (`rust/adapters/claude/src/dedupe.rs`) e aplica preços (`rust/crates/ccusage-core/src/cost.rs`).

Projeto é a primeira pasta abaixo de `projects`; a sessão é o nome do arquivo ou da pasta, e `subagents/` pertence à sessão pai (`extract_session_parts` em `paths.rs`). Regras resumidas em `rust/adapters/claude/src/README.md`.

## O que aproveitar no Kikito

### Regras de repetição (sem elas o custo sai inflado)
- **O que a pessoa ganha:** número confiável.
- **Como fizeram:** (1) com `requestId`, chave `message.id` + `requestId` entre todas as sessões, porque respostas são copiadas para vários arquivos; (2) sem `requestId`, `message.id` + sessão + horário; (3) cada bloco de conteúdo vira uma linha com o mesmo uso: juntam pela cadeia `parentUuid`; (4) cópias `isSidechain` de mensagens do pai saem; (5) linhas com `forkedFrom.sessionId` de outra sessão saem. `rust/adapters/claude/src/dedupe.rs`, `rust/adapters/claude/src/daily/response_chain.rs`
- **Detalhe que importa:** entre duplicatas vence a da conversa principal e depois a de mais tokens; o preço nunca decide.

### Armadilhas do formato
- **O que a pessoa ganha:** total que bate mesmo com compactação e consultor.
- **Como fizeram:** `cache_creation_input_tokens` é o total e `cache_creation.ephemeral_5m/1h_input_tokens` só diz a parte de 1 h; a cópia deixada pela autocompactação vem zerada e não conta; uso de consultor está em `usage.iterations` do tipo `advisor_message`, cobrado no modelo dele; `speed: fast` custa mais; registros sintéticos com nulo são ignorados em silêncio. `rust/adapters/claude/src/usage_wire.rs`, `rust/adapters/claude/src/advisor.rs`
- **Detalhe que importa:** o formato mudou várias vezes; os comentários citam a versão do Claude Code. Ler de forma tolerante.

### Preços
- **O que a pessoa ganha:** custo certo sem depender da rede e que se atualiza.
- **Como fizeram:** tabela embutida no binário, atualização opcional pelo JSON do LiteLLM e models.dev (`rust/crates/ccusage-core/src/pricing/fetch.rs`), ajustes do usuário por cima. Sem a taxa de cache: escrita 5 min = 1,25x a entrada, 1 h = 2x, leitura 0,1x; no Opus/Sonnet 5.5 a leitura é 0,05x e no Fable/Mythos 5.1 e 5.2 é 0,025x (`rust/crates/ccusage-core/src/pricing/data.rs`).
- **Detalhe que importa:** há modo que usa `costUSD` quando a linha traz e só calcula quando falta; modelo sem preço é apontado, não vira zero silencioso. Há faixa acima de 200 mil tokens por requisição em alguns modelos (`rust/crates/ccusage-core/src/pricing/rates.rs`).

### Bloco de 5 horas e ritmo de consumo
- **O que a pessoa ganha:** quanto já gastou na janela atual, quanto falta e a projeção.
- **Como fizeram:** o bloco começa na hora cheia da primeira mensagem e fecha após 5 h ou após pausa maior que isso; está ativo se a última mensagem é recente. `rust/adapters/claude/src/blocks.rs`
- **Detalhe que importa:** é estimativa local, não o limite oficial da conta. O horário de reset aparece na própria mensagem de limite (`rust/adapters/claude/src/load.rs`).

### Ler só o que mudou
- **O que a pessoa ganha:** painel rápido com gigabytes de histórico.
- **Como fizeram:** com data inicial, descartam arquivos pelo horário de modificação (folga de 1 dia), sondando parentes para não perder o original de uma cópia (`rust/adapters/claude/src/paths.rs`); a linha de status guarda a saída e só recalcula se o transcript mudou (`rust/adapters/claude/src/commands/statusline.rs`).
- **Detalhe que importa:** no Kikito, vale um índice incremental por arquivo (posição lida); é ideia nossa, não vi isso neles.

## Ressalvas
Não conferi as tabelas embutidas de preço base dos modelos atuais; usar a documentação oficial ao implementar. Não vi uso do campo `cwd` para nomear o projeto: o nome é a pasta codificada, e para casar com os projetos do Kikito o `cwd` da linha tende a ser melhor (não confirmado neles). Os arquivos `.claude` e `.agents` do repositório são instruções para agentes e não foram abertos.
