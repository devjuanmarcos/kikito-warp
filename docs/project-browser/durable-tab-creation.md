# Criação durável de abas

Implementação iniciada em 01/12/2026. Validação local do contrato concluída; a pane e as demais
operações do navegador continuam pendentes.

Evidência: a suíte final do modelo passou com 56 testes, incluindo os sete cenários de
criação preparada; Clippy de todos os alvos do modelo passou. Logs:
`target/project-browser-creation-core-final.log` e `target/project-browser-creation-core-clippy.log`.
Para não aguardar o lock da compilação do aplicativo, a execução final do modelo usou
`--offline --target-dir target/project-browser-core-validation`.

Controle negativo em uma cópia isolada sob `target/project-browser-creation-mutation`: remover
a comparação com a sessão-base fez falhar os testes de exclusão do projeto e de criações
concorrentes (cinco outros cenários passaram). Log: `target/project-browser-creation-mutation.log`.
A primeira tentativa desse controle não compilou por faltar a feature serde do URL no manifesto
isolado; o manifesto foi corrigido antes de observar as duas falhas esperadas. A cópia principal
não foi modificada pelo controle. Os dez testes finais do coordenador e Clippy de biblioteca e
testes do aplicativo passaram. Log: `target/project-browser-creation-app-clippy.log` (8m36).
A formatação dos seis arquivos Rust alterados foi executada por último, sem repetir testes
ou lint depois dela. As alterações seguintes neste checkpoint foram apenas documentação e backup.

`BrowserCoordinator::open_project_tab` é a entrada interna Windows para abrir uma aba em um
projeto existente. Recebe o proprietário explicitamente; não infere identidade a partir da pane
em foco. É uma entrada de confiança da GUI. O resolvedor de terminais e a autorização de agentes
continuam pendentes e devem anteceder seu uso por CLI/CDP.

## Contrato

1. Validar catálogo de projetos, projeto de destino, estado restaurado, escritor e URL estrita.
2. Preparar `PreparedTabCreation` sem modificar metadados publicados nem abrir um controlador.
3. Enfileirar o snapshot imediatamente e manter a tarefa de confirmação no coordenador.
4. Revalidar o projeto e os metadados após a confirmação de gravação.
5. Publicar a aba com os mesmos IDs que foram salvos, preservando controladores, concessões e
   comandos em andamento das abas existentes.

O retorno `PendingTabCreation` fornece o ID reservado e `wait()` confirma o resultado sem manter
um empréstimo do modelo GUI. Descartar esse retorno não cancela a tarefa mantida pelo coordenador.
Enquanto ela está pendente, outra criação e `persist_current` são recusados; isso impede que um
snapshot anterior seja gravado sobre a aba ainda não publicada. O chamador pode observar
`is_creating_tab` e `tab_creation_error` para mostrar o estado.

Falha na fila, no escritor ou na confirmação não publica a aba. Remover o projeto durante a
espera também impede a publicação. No fluxo real, a remoção do projeto e a limpeza dos metadados
duráveis continuam sob a transação de workspace existente; esta operação não cria outro catálogo.

`prepare_open_tab`/`commit_open_tab` pertencem ao modelo de domínio e não conhecem SQLite ou GUI.
O commit rejeita uma sessão-base que tenha mudado. Seu merge afeta apenas a sessão de destino
e os índices da nova aba, preservando o estado volátil existente.

A remoção de outro projeto durante a confirmação não invalida a sessão de destino nem restaura
os metadados removidos. Uma comparação global anterior rejeitava esse caso indevidamente. O
regression test falhou nessa implementação anterior numa cópia isolada e passou com a comparação
por sessão. Evidência negativa: `target/project-browser-creation-unrelated-project-negative.log`.
A execução do aplicativo iniciada antes desse ajuste não representa a revisão final e foi seguida
por uma execução da revisão corrigida.

A execução anterior terminou com nove testes do coordenador aprovados (18m07 de compilação,
0,11 s de execução). Log preservado em
`target/project-browser-creation-app-tests-before-session-scope.log`. A execução da revisão final,
incluindo o novo teste de remoção de outro projeto, passou com dez testes (14m31 de compilação,
0,11 s de execução). Log: `target/project-browser-creation-app-tests-final.log`.

## Limites

A operação ainda precisa ser consumida pela pane do navegador. Ela não abre automaticamente um
controlador WebView2: o host o solicitará quando a aba persistida ficar visível. Navegação, fechar,
selecionar, reordenar e editar outras propriedades ainda precisam de operações duráveis próprias.
Essas futuras operações devem respeitar a serialização enquanto houver criação pendente.

Se o aplicativo terminar durante a espera, uma gravação já enfileirada pode concluir. A restauração
seguinte usa o estado do SQLite; a interrupção da confirmação não é evidência de rollback.

Os testes do coordenador verificam o contrato de confirmação usando a fila real de `ModelEvent`
com respostas controladas, sem simular uma gravação SQLite. A persistência SQLite e sua remoção
por projeto têm uma suíte própria. Nenhum desses testes substitui a prova de UI e restauração
no aplicativo completo.
