# beekeeper-studio/beekeeper-studio

| Campo | Valor |
|---|---|
| Área | bancos |
| Estrelas | 24008 em 2026-12-24 |
| Último push | 2026-12-24 (v6.3.7) |
| Licença | GPL-3.0 na edição comunidade (`LICENSE.md`), comercial em `apps/studio/src-commercial/` · só a ideia |
| Stack | Electron, Vue, TypeScript |
| Windows | sim: a descrição do repositório cita Linux, macOS e Windows |

## O que é
Cliente de SQL que aposta em poucas telas, bem resolvidas.

## Como funciona
Conexão salva, barra de tabelas, grade editável e editor. Os drivers em `apps/studio/src/lib/db/clients/` herdam de uma classe base.

## O que aproveitar no Kikito

### Alterações pendentes: aplicar, descartar ou copiar como SQL
- **O que a pessoa ganha:** nada muda no banco até aplicar.
- **Como fizeram:** `apps/studio/src/components/tableview/TableTable.vue` acumula inclusões, edições e exclusões; `apps/studio/src/components/common/PendingChangesButton.vue` oferece Aplicar (Ctrl+S) e Copiar como SQL (Ctrl+Shift+S).
- **Detalhe que importa:** ordenar ou filtrar avisa que descartaria pendências; a aba fica marcada como não salva.

### Sem chave primária, sem edição
- **O que a pessoa ganha:** não atualiza várias linhas por engano.
- **Como fizeram:** `editable` em `apps/studio/src/components/tableview/TableTable.vue` exige chave primária, ser tabela e a conexão não ser só leitura; a tela explica o motivo.
- **Detalhe que importa:** sem chave ainda permite inserir.

### Só leitura por conexão, aplicado no driver
- **O que a pessoa ganha:** vale na grade e no editor.
- **Como fizeram:** `readOnlyMode` em `apps/studio/src/common/appdb/models/saved_connection.ts`; `violatesReadOnly` em `apps/studio/src/lib/db/clients/BasicDatabaseClient.ts` identifica cada comando e só aceita listagem e informação (`apps/studio/src/lib/db/clients/utils.ts`).
- **Detalhe que importa:** a trava fica no ponto de execução, não só nos botões. Há um `overrideReadonly` interno.

### Resultado grande por cursor
- **O que a pessoa ganha:** exportar milhões de linhas sem estourar a memória.
- **Como fizeram:** `apps/studio/src/lib/db/clients/mysql/MySqlCursor.ts` pausa a conexão ao encher o lote.
- **Detalhe que importa:** contrapressão no socket, em vez de `OFFSET` repetido. Em Rust, o equivalente é o fluxo de linhas do driver.

### Conexão com cor e histórico de consultas
- **O que a pessoa ganha:** reconhece o ambiente de relance e recupera o que rodou.
- **Como fizeram:** `labelColor` em `apps/studio/src/common/appdb/models/saved_connection.ts`; `apps/studio/src/common/appdb/models/used_query.ts` guarda texto, banco, conexão, estado e número de registros.
- **Detalhe que importa:** o texto não vem na listagem (só o resumo), o que mantém a lista leve.

## Ressalvas
Parte dos drivers e recursos é paga. Não vi na árvore servidor MCP nem descoberta por `.env` ou contêiner. Autocompletar e a tela de importar conexões não foram analisados (não confirmado). Nada foi executado.
