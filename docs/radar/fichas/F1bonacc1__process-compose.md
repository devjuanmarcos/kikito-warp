# F1bonacc1/process-compose

| Campo | Valor |
|---|---|
| Área | ambientes |
| Estrelas | 3008 em 2026-12-24 |
| Último push | 2026-12-23 (v1.130.0) |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | Go; TUI, API REST/WebSocket e servidor MCP |
| Windows | sim: `src/command/stopper_windows.go` encerra a árvore com `taskkill /F /T` |

## O que é
"docker compose" para processos comuns, sem contêiner: dependências, sondas de saúde, reinício, logs e consumo, num YAML.

## Como funciona
O YAML é carregado e validado (`src/loader/validators.go`: ciclo, dependência desligada, `process_healthy` sem sonda). Cada processo espera suas dependências pela condição pedida (`src/app/project_runner.go`: started, completed, completed_successfully, healthy, log_ready) e roda num laço de início, sondas e reinício (`src/app/process.go`).

## O que aproveitar no Kikito

### "Pronto" de verdade: sonda ou linha de log
- **O que a pessoa ganha:** o front só sobe quando a API responde, não quando o processo nasce.
- **Como fizeram:** `src/health/probe.go` (`http_get` ou `exec`; atraso inicial, período 10 s, timeout 1 s, 3 falhas) e `ready_log_line` em `src/app/process.go` (o texto aparecer na saída). `src/health/health_checks.go` executa.
- **Detalhe que importa:** falha fatal de prontidão derruba o processo e a política de reinício decide o resto. Já a falha da sonda de vida, pelo código lido (`onLivenessCheckEnd`), só registra no log e avisa processos daemon: não copiar supondo que reinicia.

### Política de reinício com limite
- **O que a pessoa ganha:** serviço que cai volta sozinho, sem laço infinito.
- **Como fizeram:** `availability.restart` (`no`, `on_failure`, `exit_on_failure`, `always`), `backoff_seconds` e `max_restarts` em `src/types/process.go`, aplicados em `isRestartable` (`src/app/process.go`).
- **Detalhe que importa:** parada pedida pela pessoa nunca reinicia; a espera do intervalo é cancelável; `max_restarts: 0` é ilimitado; `success_exit_codes` evita tratar Ctrl+C (130) como falha. O detector de laço (`src/watcher/flap.go`) conta reinícios numa janela, mas vale para o modo de vigiar arquivos.

### Consumo e portas por serviço
- **O que a pessoa ganha:** ver qual serviço come memória e em que porta subiu.
- **Como fizeram:** soma RSS e CPU do processo e de todos os descendentes (`getProcResourcesRecursive` em `src/app/process.go`); portas pela ferramenta `pc_process_ports` (`src/mcp/control_tools.go`).
- **Detalhe que importa:** sem somar os filhos, um `npm run dev` mostraria quase zero. A leitura é espaçada por uma taxa de atualização.

### Ferramentas MCP de diagnóstico
- **O que a pessoa ganha:** o agente descobre sozinho por que algo está parado.
- **Como fizeram:** `src/mcp/control_tools.go` tem `pc_project_dependency_graph` (estado e condição de cada aresta), `pc_project_is_ready` e `pc_process_logs_search` (ranking BM25 nos logs, com `top_k` e limite de linhas por processo). As ferramentas de controle são opcionais (`expose_control_tools` em `src/types/mcp.go`).
- **Detalhe que importa:** a busca avisa que o resultado vem por relevância, não por tempo, e devolve o índice do trecho para reordenar.

### Logs juntos com nome colorido
- **O que a pessoa ganha:** uma só saída para API e front.
- **Como fizeram:** `src/cmd/logs.go` aceita `a,b,c` ou um namespace e prefixa cada linha; `src/pclog/process_log_buffer.go` é um anel de 1000 linhas que entrega o histórico e depois o ao vivo sem duplicar.
- **Detalhe que importa:** observador lento não bloqueia a escrita; a tela limpa pelo programa é tratada em `src/tui/log-viewer.go`.

### Linha do tempo de subida
- **O que a pessoa ganha:** saber qual serviço atrasa o ambiente.
- **Como fizeram:** guarda início, pronto e fim por processo (`src/types/process.go`) e imprime a cadeia crítica (`src/cmd/analyze_critical_chain.go`).
- **Detalhe que importa:** quem nunca ficou pronto aparece no topo.

## Ressalvas
Há "receitas" (modelos) baixadas de um repositório próprio (`src/recipe/manager.go`); o conteúdo desse repositório não foi examinado. `src/app/startup_limiter.go` limita partidas simultâneas, útil só em máquina apertada. Nada foi executado.
