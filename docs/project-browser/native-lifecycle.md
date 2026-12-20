# Ciclo de vida do host nativo — 01/12/2026

O coordenador Windows possui um runtime nativo preguiçoso e observa o WorkspaceModel real.
O perfil usa o diretório de estado da instalação, em browser/profile, sem projeto ou
organização no caminho. Um ambiente WebView2 atende às criações concorrentes. A produção
não habilita porta de depuração.

Cada solicitação informa WindowId e BrowserTabId explícitos. O host reserva a geração,
cria a página composta oculta, consulta o target nativo e publica o vínculo apenas se a
reserva continuar válida. O coordenador verifica novamente a existência do projeto.
Cancelar revoga a reserva, mas mantém a tarefa até o callback terminar, permitindo fechar
explicitamente um controller atrasado.

Ao remover um projeto, o observador remove suas sessões, invalida reservas e retira os
controllers de circulação. O host oculta os controllers retirados e conserva referências
enquanto houver comandos emitidos. Após a drenagem, Close é explícito e idempotente.
Uma falha na limpeza visual não impede a tentativa de fechar o controller. Falhas de
limpeza conservam o recurso para uma próxima tentativa.

O fluxo submit_local_workspace_change aguarda a resposta síncrona do writer SQLite antes
de remover o projeto do WorkspaceModel. A remoção persistente pertence à transação já
existente; o observador não enfileira outro snapshot do navegador. Um catálogo que falhou
na restauração não autoriza abertura nem poda metadados usando um workspace vazio.

O probe usa o mesmo NativeBrowserRuntime. Ele emite uma consulta CDP, confirma Pending,
retira o controller, aguarda a consulta e confirma seu token no modelo. Só então verifica
o fechamento e recria a aba com outra geração. O smoke também verifica a ausência do target
retirado no endpoint de depuração. Essa prova não cobre crash nem todos os comandos CDP.

## Validação

- Compilação inicial do aplicativo: passou, em target/project-browser-app-native-check.log.
- Modelo: 46 testes passaram, em target/project-browser-native-host-model-tests.log.
- Coordenador: seis testes passaram, incluindo exclusão de projeto e restauração falha,
  em target/project-browser-native-host-app-tests.log.
- Clippy de app/lib/testes e do modelo: passou. Logs com prefixo
  target/project-browser-native-host-{app,model}-clippy.log.
- Smoke composto passou: target/project-browser-evidence/run-BQ8kGn.
- Prova sem porta passou: target/project-browser-identity-no-port/45f2864eaef447849cc4935ddf7d66b7.
- Smoke HWND passou na repetição: target/project-browser-evidence/run-sUgesm. A tentativa
  anterior, run-ZUbuCY, perdeu localStorage após reinício, apesar dos cookies preservados.
  O resultado repetido não resolve essa intermitência nem aprova durabilidade do shutdown.
- O primeiro smoke composto, run-xNI9ie, detectou que o probe não exibia as páginas após
  recebê-las ocultas. A publicação da visibilidade foi corrigida e o novo smoke passou.
- Clippy final do host/testes/exemplo: passou, em
  target/project-browser-native-host-platform-clippy.log.

## Pendências

A API abre abas existentes no modelo. Ainda faltam criação durável acionável pelo usuário,
pane completa, resolvedor de terminal e gateway CDP. Encerramento do aplicativo, callbacks
que nunca chegam, crash do renderer, fechamento de janela e retries programados precisam
de tratamento. A falha intermitente de persistência deve ser investigada nesse trabalho.
O gate físico de reentrada do ponteiro e o OAuth real continuam abertos. O aplicativo
instalado não foi atualizado.

A pesquisa de reaproveitamento e a proposta de encaixe visual estão em
[github-reuse-research.md](github-reuse-research.md). Nenhuma dependência de browser ou UI
externa foi adotada por causa dessa pesquisa.
