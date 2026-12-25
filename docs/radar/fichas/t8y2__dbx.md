# t8y2/dbx

| Campo | Valor |
|---|---|
| Área | bancos |
| Estrelas | 34516 em 2026-12-24 |
| Último push | 2026-12-24 (v0.6.84) |
| Licença | Apache-2.0 · pode adaptar código (o repositório traz pacotes de terceiros em `vendor/`, com licenças próprias) |
| Stack | Rust e Tauri com Vue; `tokio-postgres`, `mysql_async`, `tiberius`, `rusqlite`, `redis`, `mongodb`, `sqlparser` |
| Windows | sim: README cita instalação por Scoop e WinGet |

## O que é
Cliente de banco leve com muitos bancos, IA e um servidor MCP. É o mais próximo da nossa pilha (Rust).

## Como funciona
A interface guarda conexões; o núcleo em `crates/dbx-core/` executa, classifica o risco do SQL com `sqlparser` e grava histórico. O servidor `crates/dbx-mcp/` usa as mesmas conexões com uma política própria.

## O que aproveitar no Kikito

### Porta de só leitura por análise do SQL
- **O que a pessoa ganha:** o agente consulta sem conseguir escrever.
- **Como fizeram:** `crates/dbx-core/src/query/read_only_gate.rs` exige um único comando, classificado como leitura (`crates/dbx-sql-core/src/sql_risk.rs`), sem troca de banco.
- **Detalhe que importa:** falha fechado quando não consegue analisar; pega `FOR UPDATE`, CTE que escreve e `EXPLAIN ANALYZE` (que executa de verdade); a mensagem é genérica.

### Produção marcada e desbloqueio com prazo
- **O que a pessoa ganha:** não apaga produção por distração.
- **Como fizeram:** conexão ou banco marcado como produção (`is_production_database` em `crates/dbx-core/src/safety/production_safety.rs`), selo PROD (`apps/desktop/src/components/common/ProductionContextBadge.vue`) e, em conexão só leitura, escrita liberada por 1 ou 5 minutos (`crates/dbx-core/src/safety/write_unlock.rs`).
- **Detalhe que importa:** o marcador salvo nunca muda, e a janela não vale para MCP nem CLI.

### Prévia do que o UPDATE ou DELETE vai afetar
- **O que a pessoa ganha:** vê as linhas, e os valores novos, antes de executar.
- **Como fizeram:** `crates/dbx-sql-core/src/dml_preview_sql.rs` reescreve o DML como `SELECT *, <novo valor> AS "col (new)"`.
- **Detalhe que importa:** recusa o que não sabe reescrever; funções com efeito colateral rodam também na prévia.

### MCP com níveis, confirmação na tela e limite de linhas
- **O que a pessoa ganha:** cada agente vê só o que foi liberado e operação perigosa pergunta antes.
- **Como fizeram:** níveis `read_only`, `safe_write`, `high_risk_write` por conexão e banco (`crates/dbx-core/src/ai/mcp_access.rs`); aprovação de SQL com token de uso único, revalidada depois do diálogo (`crates/dbx-mcp/src/server.rs`); `crates/dbx-mcp/src/approval.rs`. `dbx_execute_query` devolve 100 linhas por padrão, máximo 1000, e permite fatiar células longas.
- **Detalhe que importa:** o texto a aprovar nunca é truncado, pois o final pode mudar o sentido; há uma ferramenta de consulta separada, marcada como só leitura.

### Histórico com origem e reversão
- **O que a pessoa ganha:** saber o que o agente rodou, e quando.
- **Como fizeram:** `crates/dbx-core/src/persistence/history.rs` guarda SQL, conexão, duração, erro, linhas afetadas, `rollback_sql`, origem e a chamada MCP; teto de 1000 entradas.
- **Detalhe que importa:** agente e pessoa no mesmo histórico.

### Colar uma URL de conexão
- **O que a pessoa ganha:** um `DATABASE_URL` preenche o formulário.
- **Como fizeram:** `parseConnectionUrl` em `apps/desktop/src/lib/connection/connectionUrl.ts`; há importadores em `apps/desktop/src/lib/imports/dbeaverImport.ts` (conteúdo não examinado).
- **Detalhe que importa:** serve de base para lermos o `.env` do projeto, coisa que o DBX não faz (não encontrei descoberta por `.env` nem por contêiner).

## Ressalvas
Superfície enorme (server.rs com mais de 8 mil linhas); copiar ideias, não o conjunto. Autocompletar, diagrama, exportação, paginação da grade e a geração de `rollback_sql` não foram examinados (não confirmado). Os arquivos têm comentários em chinês. Nada foi executado.
