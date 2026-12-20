# Vínculos de runtime e conclusões assíncronas

Checkpoint de 01/12/2026. `BrowserModel` agora mantém vínculos voláteis de runtime junto às
regras de ownership e lease. O probe nativo usa esse registro; o coordenador do app ainda não
cria ou encerra controllers reais.

Antes da criação assíncrona, `prepare_runtime` reserva a aba e devolve uma geração opaca.
`bind_runtime` exige a mesma geração ainda vigente e um target ID não vazio, que não esteja
vinculado a outra aba. A reserva exclusiva impede duas inicializações concorrentes. Se a
criação ou consulta nativa falhar, o probe cancela a reserva e descarta o controller que acabou
de criar; não fecha um controller novo por engano usando apenas o ID da aba.

Mover a aba para outro grupo, fechá-la ou excluir o projeto invalida a reserva e o vínculo.
Uma mudança de ida e volta ao mesmo grupo não torna o ticket antigo válido novamente.
Mover para o grupo atual é idempotente. Erros de validação anteriores à mudança preservam
o vínculo que já existia.

`resolve_runtime` exige lease válido e runtime pronto. `authorize_runtime` revalida lease
e geração de um comando que foi resolvido antes de entrar na fila. Detach e cancelamento
válidos revogam o lease; um detach ou cancelamento atrasado não afeta o substituto. Mesmo
que o motor reutilize o texto do target ID, a geração antiga permanece inválida.

Eventos de documento podem usar `update_document_from_runtime`: somente o vínculo vigente
pode atualizar URL e título. Isso impede que um callback do controller antigo sobrescreva
metadados de uma aba recriada ou transferida. Takeover humano revoga o agente e preserva
o vínculo da página para a navegação manual.

Os vínculos, tickets e gerações não entram no snapshot. Restaurar mantém os IDs de abas e
seus metadados, mas exige criar vínculos e leases novos. Não houve mudança de schema SQLite.

## Evidências

- 37 testes do modelo passaram. Incluem nove exemplos novos de lifecycle/escopo e uma
  propriedade com 64 casos de substituição repetida reutilizando o mesmo target ID. Junto
  às três propriedades existentes, são 256 casos gerados, com seeds fixas registradas nos testes.
- Nove testes SQLite passaram após a mudança.
- O probe registrou os controllers reais pelo modelo antes de anunciar prontidão. Os smokes
  composto (`run-PBQgd0`) e HWND (`run-fXczJo`) passaram, incluindo duas páginas com a mesma URL,
  navegação independente, perfil compartilhado e reinício.
- A prova sem porta passou em `c178fd90d33340f1ad2aeeb2a5c807a0`, com dois targets distintos,
  nenhum listener TCP do processo do browser no ponto medido e encerramento normal.
- Clippy passou com `-D warnings` para modelo/persistência e para lib/testes/exemplo nativo.

Resultados promovidos: `evidence/runtime-binding-{composed,windowed,no-port}.json`.
Logs: `target/project-browser-runtime-binding-final-tests.log`,
`target/project-browser-runtime-binding-storage-tests.log`,
`target/project-browser-runtime-binding-model-storage-clippy.log` e
`target/project-browser-runtime-binding-native-clippy.log`.

## Trabalho ainda necessário

O rastreamento e a autorização de drenagem agora estão no modelo, conforme
[command-drain.md](command-drain.md). O host deve integrar a conclusão ao callback real,
aguardar a barreira antes de entrada humana/transferência e fechar os controllers invalidados.
A remoção do vínculo no modelo não faz esse fechamento físico nem cancela I/O já emitido.
Falta integrar esse ciclo ao coordenador do app, às remoções persistidas de projetos e aos
callbacks de navegação/crash. A geração ainda não está no caminho de emissão do gateway CDP.

O CDP cru dos probes continua ignorando os guards do modelo: os smokes provam a correspondência
dos vínculos, não enforcement de protocolo. Broker autenticado, filtragem de targets/sessões,
CLI/MCP, interface e os gates de entrada/OAuth continuam pendentes. A falha de reentrada do
ponteiro está registrada em [input-gate.md](input-gate.md); não houve aprovação desse gate.
O aplicativo instalado não foi substituído. A validação cloud não foi iniciada com o gate
local ainda aberto; as verificações deste checkpoint foram locais no Windows.
