# gitbutlerapp/gitbutler

| Campo | Valor |
|---|---|
| Área | git |
| Estrelas | 22140 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | FSL-1.1-MIT (`LICENSE.md`; a API responde NOASSERTION) · só a ideia |
| Stack | Rust, Tauri, Svelte |
| Windows | parcial na prova: há código específico (`crates/but-tty/src/terminal/pty/windows.rs`); instalador não conferido |

## O que é
Cliente Git com vários ramos aplicados ao mesmo tempo na mesma pasta, histórico de operações reversível e uma CLI (`but`) feita também para agentes.

## Como funciona
Antes de cada operação grava um retrato do repositório (`crates/gitbutler-oplog/src/oplog.rs`). Cada trecho alterado recebe um identificador e pode ser atribuído a um ramo (`crates/but-hunk-assignment/src/lib.rs`). O agente aprende o fluxo por uma skill (`crates/but/skill/SKILL.md`).

## O que aproveitar no Kikito

### Retrato antes de cada operação, inclusive arquivos não commitados
- **O que a pessoa ganha:** desfazer descarte, stash, rebase ou qualquer ação, mesmo o que o reflog não vê, e uma linha do tempo de tudo.
- **Como fizeram:** uma árvore Git com índice, conflitos, arquivos de trabalho e refs vira um commit numa cadeia própria; restaurar também gera entrada, o que dá o refazer. `crates/gitbutler-oplog/src/oplog.rs`, tipos de operação em `crates/gitbutler-oplog/src/entry.rs`
- **Detalhe que importa:** para o GC não apagar, penduram a cadeia no reflog de um ramo próprio, sem aparecer em `git log --all` (`crates/gitbutler-oplog/src/reflog.rs`). Restaurar não mexe em ramo que outro worktree avançou depois.

### Marcar qual agente fez cada operação
- **O que a pessoa ganha:** na linha do tempo, saber se foi ela, o Claude ou o Codex.
- **Como fizeram:** detectam o agente por variáveis de ambiente (`CLAUDECODE`, `CODEX_THREAD_ID` e outras) e gravam um trailer no retrato. `crates/but-utils/src/detect_agent.rs`, `crates/gitbutler-oplog/src/oplog.rs`
- **Detalhe que importa:** o Kikito é o dono do terminal e sabe qual painel rodou o quê; pode ser mais exato que variável de ambiente.

### Mudanças por agente na mesma pasta
- **O que a pessoa ganha:** dois agentes na mesma cópia, cada um commitando só o seu.
- **Como fizeram:** cada trecho tem identidade estável entre edições e é reconciliado com o diff atual; a skill manda o agente commitar apenas os IDs que ele mudou, porque pode haver edição de outros. `crates/but-hunk-assignment/src/reconcile.rs`, `crates/but/skill/SKILL.md`
- **Detalhe que importa:** quando dois trechos se fundem, fica o ID do maior. No Kikito a atribuição poderia vir das chamadas de edição do transcript de cada sessão (ideia nossa, não é deles).

### Saber de quais commits cada mudança depende
- **O que a pessoa ganha:** aviso antes de separar ou reordenar algo que geraria conflito.
- **Como fizeram:** mantêm por arquivo uma lista de faixas de linhas com o commit que as introduziu, como um blame incremental. `crates/but-hunk-dependency/README.md`
- **Detalhe que importa:** li o README e não o algoritmo (não confirmado no código).

### Cache de CI por ramo
- **O que a pessoa ganha:** estado do CI na tela sem esperar a rede.
- **Como fizeram:** tabela local por referência e `head_sha`, com idade máxima; resposta vazia legítima substitui o cache, falha de rede o preserva. `crates/but-forge/src/ci.rs`, `crates/but-db/src/table/ci_checks.rs`
- **Detalhe que importa:** a distinção entre "sem CI" e "não consegui consultar".

## Ressalvas
FSL proíbe uso concorrente; não copiar código. Ramos paralelos dependem de um ramo de workspace próprio que muda como o `git` comum enxerga o repositório: não vale trazer. Também há `crates/but-agentlog`, que guarda transcripts de agentes como metadados do Git para outro agente retomar o contexto de um ramo. A skill é dirigida a agentes; foi lida como dado.
