# zellij-org/zellij

| Campo | Valor |
|---|---|
| Área | terminais |
| Estrelas | 36836 em 2026-12-24 |
| Último push | 2026-12-23 |
| Licença | MIT · pode adaptar código |
| Stack | Rust, plugins WASM |
| Windows | sim: há `zellij-server/src/os_input_output_windows.rs` e testes Windows (não rodado) |

## O que é
Multiplexador de terminal com sessões que ressuscitam, layouts em KDL e, agora, uma caixa de entrada de "atenção" que junta o que precisa de você em todas as sessões.

## Como funciona
O servidor guarda as sessões. A cada 60 s (padrão) grava layout e, opcionalmente, conteúdo dos painéis (`zellij-server/src/background_jobs.rs`, `zellij-utils/src/session_serialization.rs`). Cada painel emite sinais (`zellij-server/src/attention/signals.rs`) que um rastreador converte em um estado (`zellij-server/src/attention/tracker.rs`).

## O que aproveitar no Kikito

### Um estado de atenção por painel, com várias fontes
- **O que a pessoa ganha:** sabe qual agente espera resposta, qual terminou e qual falhou, sem abrir aba por aba.
- **Como fizeram:** estados `Idle, Working, NewOutput, Quiet, Done, Failed, NeedsYou` e fontes separadas: status declarado pelo programa, notificação OSC, sino, comando do shell, processo em primeiro plano, regra de silêncio e "vigiar" (`zellij-utils/src/attention.rs`). O rastreador monta candidatos e escolhe um (`fn candidates`, `tracker.rs`).
- **Detalhe que importa:** evitam falso alarme ignorando saída por 3 s no início e 1,5 s após redimensionar; a regra de silêncio só vale se antes houve saída contínua (`STEADY_ACTIVITY_PERCENT = 60`); comando interativo não vira "Done".

### Protocolo para o programa declarar o próprio estado
- **O que a pessoa ganha:** "bloqueado, pedindo permissão" em vez de adivinhação.
- **Como fizeram:** sequência de escape com `idle, working, done, blocked, error` e tipos `permission, question, auth`, com progresso, título e mensagem, e resposta a uma consulta de suporte (`zellij-server/src/attention/program_status.rs`).
- **Detalhe que importa:** limites duros (4 KiB por sequência, 2 KiB de mensagem, 256 registros) porque o texto vem de qualquer programa. Registros com id permitem subagentes.

### Caixa de entrada entre sessões
- **O que a pessoa ganha:** uma lista única; dali vê, pula para o painel, dispensa ou digita nele.
- **Como fizeram:** `default-plugins/session-manager/src/inbox.rs` (itens visto/não visto, silenciar por painel, aba ou sessão em `tracker.rs`; visão ao vivo com `<Alt ENTER>` para digitar).

### Ressurreição sem rodar comando sozinho
- **O que a pessoa ganha:** reabre o trabalho após reiniciar o PC, sem disparar um `deploy` de novo.
- **Como fizeram:** o layout salvo é KDL legível e todo painel com comando recebe `start_suspended true` (`serialize_start_suspended` em `session_serialization.rs`). Lista de sessões mortas com apagar uma ou todas (`default-plugins/session-manager/src/resurrectable_sessions.rs`).
- **Detalhe que importa:** `$` é escapado no comando salvo; apagar todas pede confirmação.

## Ressalvas
- Busca é por painel, sobre linhas quebradas e com caixa dobrada (`zellij-server/src/panes/search.rs`); a opção "palavra inteira" tem comentário de pendência no código. Não vi busca em todos os painéis (não confirmado).
- A caixa de atenção é recente (v0.46.2, 2026-12-23); maturidade não confirmada.
