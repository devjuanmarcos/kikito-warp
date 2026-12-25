# dbgate/dbgate

| Campo | Valor |
|---|---|
| Área | bancos |
| Estrelas | 7429 em 2026-12-24 |
| Último push | 2026-12-20 (v7.4.0) |
| Licença | GPL-3.0 · só a ideia |
| Stack | JavaScript e Svelte, Electron ou web; drivers em plugins |
| Windows | sim: o README oferece o aplicativo para Windows |

## O que é
Cliente amplo (SQL e NoSQL), desktop e web, com edição de dados em lote e versão paga.

## Como funciona
A grade acumula mudanças num "change set", gera o SQL, mostra num diálogo e só então executa (`packages/datalib/src/ChangeSet.ts`, `packages/web/src/modals/ConfirmSqlModal.svelte`).

## O que aproveitar no Kikito

### Salvar mostra o SQL antes
- **O que a pessoa ganha:** edita várias células, confere o script, aceita, cancela ou abre no editor.
- **Como fizeram:** `changeSetToSql` em `packages/datalib/src/ChangeSet.ts` e `packages/web/src/modals/ConfirmSqlModal.svelte`.
- **Detalhe que importa:** exclusão em cascata é opção explícita, tabela por tabela; recriar tabela exige marcar uma caixa que avisa sobre produção. Já o "não perguntar de novo" é um risco que não devemos oferecer em produção.

### Página pequena e "carregar tudo" com aviso
- **O que a pessoa ganha:** tabela grande não trava.
- **Como fizeram:** `packages/web/src/datagrid/LoadingDataGridCore.svelte` carrega 100 linhas por vez (ajustável de 5 a 50000) ao rolar; `packages/web/src/modals/FetchAllConfirmModal.svelte` avisa do consumo de memória; `packages/web/src/utility/fetchAll.ts` busca em lotes e permite cancelar.
- **Detalhe que importa:** carregar tudo é sempre ato explícito e cancelável.

### Conexões declaradas pelo ambiente
- **O que a pessoa ganha:** quem sobe o projeto já encontra a conexão pronta.
- **Como fizeram:** `getPortalCollections` em `packages/api/src/controllers/connections.js` lê `CONNECTIONS` e `CONNECTION_<id>_<campo>`, ou `--databaseUrl` e `--databaseFile`.
- **Detalhe que importa:** registra no log só dados não sigilosos e avisa conexão sem `engine`. Não é descoberta automática: é configuração.

### MCP com papéis por banco e tabela
- **O que a pessoa ganha:** liberar um agente só para certas tabelas.
- **Como fizeram:** `packages/api/src/mcp.js` usa um papel próprio do MCP (`deny`, `view`, `read_content`, `write_data`, `run_script`); leitura de dados por filtro JSON estruturado, 100 linhas por padrão e 1000 no máximo.
- **Detalhe que importa:** ler tabela sem aceitar SQL livre é um modo seguro por construção. SQL livre, inserir e atualizar são só da licença Team Premium.

### Histórico em arquivo de linhas
- **O que a pessoa ganha:** busca rápida no que já rodou.
- **Como fizeram:** `packages/api/src/controllers/queryHistory.js` acrescenta em `query-history.jsonl` e lê de trás para a frente, com filtro por SQL ou banco.
- **Detalhe que importa:** sem banco local; não há limite de tamanho nesse arquivo.

### Autocompletar ao digitar
- **O que a pessoa ganha:** sugestões de colunas pelo apelido da tabela.
- **Como fizeram:** `packages/web/src/query/codeCompletion.ts`, disparado por letra, ponto ou espaço após `from`, `join`, `update`.
- **Detalhe que importa:** não dispara sem prefixo.

## Ressalvas
GPL-3.0: não copiar código. Diagrama e exportação existem na árvore (`packages/web/src/designer/DiagramDesigner.svelte`, `packages/web/src/impexp/ImportExportConfigurator.svelte`), mas não foram analisados (não confirmado). Nada foi executado.
