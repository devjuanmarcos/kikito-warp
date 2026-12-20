# Comandos em andamento e troca de controle

Checkpoint de 01/12/2026. O modelo registra cada operação emitida com um `RuntimeCommand`
opaco, associado ao vínculo e à geração do controller. `begin_runtime_command` revalida
lease e vínculo antes de registrar a operação; o host deve despachar sem ceder a execução
entre essa validação e a emissão nativa.

`finish_runtime_command` remove somente aquela operação. Confirmações repetidas ou de outra
geração não removem trabalho novo. O registro continua existindo depois de desconectar,
revogar o compartilhamento, liberar o lease, mover/fechar a aba ou excluir seu projeto.
Assim, remover os metadados não faz uma operação nativa desaparecer artificialmente.

Após takeover, `authorize_human_input` exige vínculo vigente, controle humano solicitado
e nenhuma operação pendente. Devolver o controle antes da drenagem não permite adquirir um
lease novo. Um runtime substituto da mesma aba também não pode ser preparado enquanto há
trabalho antigo, e um target ID retirado permanece reservado contra reutilização em outra
aba até a última conclusão.

O contador e as capacidades não entram no snapshot. Uma instância restaurada não aceita
confirmações da instância anterior. Isso não dispensa o host de encerrar o runtime anterior
corretamente antes de reconstruir o modelo e os controllers.

## Integração exercitada

Depois de vincular cada controller, o probe adquire um lease temporário, registra uma operação,
consulta a identidade pelo WebView2 e aguarda o callback real. Registra a conclusão tanto se
a consulta retornar sucesso quanto erro, libera o lease e só então anuncia prontidão. Em
falha de verificação, retira o vínculo e descarta o controller criado. Os testes exigem
`commands_drained: true` nas linhas de identidade; não é uma constante do relatório.

Essa consulta é uma leitura cuja conclusão é o callback. Para operações mais longas, o host
deve escolher corretamente o término: um timeout do cliente, desconexão ou aceite inicial
de navegação não significa que todo o trabalho do fluxo terminou. A barreira não promete
interromper scripts de página, desfazer requisições ou tornar o navegador completamente ocioso.

## Verificação

- 46 testes do modelo passaram: oito exemplos novos e uma propriedade nova com 64 casos
  de ordens de conclusão. São cinco propriedades e 320 casos gerados no total, com seeds fixas.
- Os casos cobrem takeover com múltiplas operações, confirmações duplicadas, devolução
  antecipada, desconexão/revogação/release, transferência, fechamento, exclusão, restauração
  e comandos negados que não podem prender o runtime de outro projeto.
- Nove testes SQLite passaram; não houve alteração de schema.
- Smokes composto `run-V6UMNx`, HWND `run-oXKPfA` e sem porta
  `6ff7a0ac3d6347e3ab9b4c5a3b3a0963` passaram com a consulta nativa rastreada.
- Clippy do modelo/persistência e de lib/testes/exemplo nativo passou com `-D warnings`.

Duas mutações em cópias sob `target/project-browser-drain-mutation-*` foram rejeitadas por
asserções. Apagar todas as operações na primeira conclusão liberou a barreira cedo; remover
a guarda de preparação permitiu criar um runtime enquanto o antigo ainda trabalhava. Os
testes correspondentes falharam com saída 101, executando exatamente um caso cada. As cópias
foram compiladas com rustc e os rlibs registrados no ambiente; o código de produção não foi
mutado. Logs das asserções estão em `evidence/command-drain-mutation-*.log`.

Resultados nativos em `evidence/command-drain-{composed,windowed,no-port}.json`. Logs locais:
`target/project-browser-command-drain-final-tests.log`,
`target/project-browser-command-drain-storage-tests.log`,
`target/project-browser-command-drain-final-model-clippy.log` e
`target/project-browser-command-drain-native-clippy.log`.

## Integração ainda pendente

O coordenador e o gateway reais devem manter as tarefas nativas vivas após a desconexão do
cliente, concluir seus tokens nos caminhos de sucesso/erro e só fechar ou transferir o
controller na ordem correta. Cancelar uma tarefa Rust não deve ser tratado automaticamente
como término do trabalho no motor. Recuperação após crash/close sem callback e notificações
de prontidão para a interface ainda precisam ser implementadas e verificadas.

A entrada física do probe e seu CDP cru ainda não passam pelo fluxo completo de takeover;
o teste valida o modelo e uma chamada nativa real, não a aplicação final dessa barreira.
Integração ao app, broker/CLI/MCP, interface, OAuth e o gate físico de reentrada do ponteiro
continuam pendentes. O aplicativo instalado não foi substituído.
