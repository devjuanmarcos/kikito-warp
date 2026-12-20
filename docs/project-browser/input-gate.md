# Entrada espacial: implementação e falha ainda aberta

Status em 30/11/2026: **gate de entrada não aprovado**. O novo componente está no checkout,
atrás de `project-browser`; o aplicativo instalado não foi substituído.

`BrowserInputSurface` usa origem pintada, clipping e z-index do WarpUI para encaminhar
movimento, saída e roda por linhas ao controller composto. Mantém frações de roda entre
eventos e desfaz a inversão horizontal aplicada pelo winit Windows. Eventos pixel-precise,
captura de arrasto, cursor, outros botões e atalhos continuam pendentes.

O Stack do probe entrega observações a todos os filhos: um overlay que consome MouseMoved
não pode impedir que a página coberta receba Leave. O ambiente mantém um único dono do
ponteiro por referência fraca. Na troca, envia a saída anterior antes do movimento novo;
uma saída atrasada de um elemento antigo não altera o novo dono. Ocultar/fechar uma página
limpa esse ownership. Isso não comprova ainda todo o comportamento de foco na ocultação.

A inicialização agora solicita renderização depois de criar as páginas. Sem isso, as áreas
de entrada do probe podiam depender de uma invalidação posterior por hover. Bounds físicos
iguais não repetem SetBounds. O controller composto preserva bounds relativos à janela,
além do offset/clip da visual, conforme o
[exemplo oficial da Microsoft](https://github.com/MicrosoftEdge/WebView2Samples/blob/main/SampleApps/WebView2APISample/ViewComponent.cpp).

## Reprodução atual

```powershell
cargo build -p warpui --example project_browser --features project-browser -j2
node script/project-browser/composition.mjs --composed --input
```

No candidato atual, a prova integrada `run-weV3Jn` terminou com saída 1. Os cliques e testes
de teclado anteriores à etapa de ponteiro passaram, assim como a entrada inicial em cada
página, a saída para o overlay e a rolagem vertical individual nas duas páginas. Ao retornar
para a primeira página no mesmo ponto usado antes, a espera por hover observado expirou.
Não foi executada a asserção final de roda horizontal nesse candidato; não considerá-la aprovada.

Sequência relevante em uma janela 1280×800, escala 1:

1. Mover para (500,300), depois (900,300), depois o overlay em (100,120).
2. Rolar em (400,300), no overlay, no cabeçalho em (500,40) e em (900,300).
3. Voltar a (400,300), antes da rolagem horizontal. O host observa o ponto, mas o hover
   da página não é restabelecido nesse caso.

As capturas de diagnóstico anteriores mostraram MouseMoved real, hit test positivo e nenhum
erro COM reportado. Em um experimento separado, mover mais um pixel restabeleceu hover.
Esse experimento alterou a entrada manualmente e **não é uma execução aprovada do teste**.
Ainda não foi determinada a causa: ponte de entrada, comportamento do runtime ou síntese
de entrada. Não atribuir a falha ao WebView2 sem uma reprodução mais isolada.

O teste não repete a roda para esconder a falha. Aguarda a confirmação DOM do movimento antes
de injetá-la e aguarda estabilização do smooth scroll antes de comparar offsets. JSON, estados
DOM e saída do host estão copiados em `evidence/pointer-reentry-*`; perfis não foram copiados.
O status genérico `inconclusive` do harness não muda o fato de que essa asserção funcional
falhou. A classificação do harness também precisa distinguir melhor falha funcional de captura.

## Verificação limitada que passou

`cargo test -p warpui --lib --features project-browser browser:: -j2`: **11 testes passaram**,
incluindo quatro novos testes de unidades/frações de roda, entrada inválida, saída atrasada e
ausência de retenção forte de páginas. Também inclui dois testes de limites físicos e cinco
testes existentes de URLs seguras. Log: `target/project-browser-pointer-owner-unit-tests.log`.

Clippy de lib, testes e exemplo passou com `-D warnings`:
`target/project-browser-pointer-owner-clippy.log`. O teste integrado falhou:
`target/project-browser-pointer-owner-full-test.log`. Esses resultados não aprovam a entrada
espacial nem substituem IME, acessibilidade, DPI alternativo, OAuth ou os demais gates do motor.

## Isolamento do observador e diagnóstico rápido

O caso também falhou com a emulação de foco do Playwright desativada (`run-jV2lxE`) e com um
observador raw CDP sem Playwright (`run-MJYX0F`). O observador raw envia apenas Runtime.evaluate
por websocket; não ativa auto-attach ou emulação de foco. Nesse caso, o DOM da primeira página
registrou movimentos em (500,236) e (400,236), mas não o movimento de retorno para (400,236).
CSS hover e o flag de mouseenter permaneceram falsos após a saída. Isso descarta emulação de
foco como causa única, mas não identifica a causa na ponte ou no runtime.

Estados DOM dessas comparações estão em `evidence/pointer-native-focus-dom.json` e
`evidence/pointer-raw-cdp-dom.json`. O diagnóstico raw usado está preservado em `evidence/`;
é um comparador histórico de ponteiro, não substitui a prova integrada ou aprova teclado.

O harness mantido ganhou `--pointer-only`, que pula cliques/teclado, preserva a sequência
estrita de ponteiro/roda e informa esse escopo no resultado. `--input` continua executando a
prova completa. Falhas após começar a entrada recebem `input-check-failed`; falhas de captura
ou prontidão continuam `inconclusive`, com fase e modo registrados. Os diagnósticos incluem
os movimentos DOM, além de hover e roda.

As tentativas mais recentes do modo mantido, `run-Gk10jD` e `run-goy2NJ`, foram inconclusivas
na captura porque o probe não ficou em primeiro plano. Nenhuma entrada foi injetada nesses
casos e eles não aprovam nem reprovam o renderer. O ramo de classificação de falha de entrada
ainda precisa de uma nova execução física com desktop disponível. A guarda de CLI rejeita
`--pointer-only` sem `--composed` antes de abrir o probe.

## Nova tentativa e classificação de perda de primeiro plano

A tentativa mantida `run-Mc4nhi`, em 01/12/2026, chegou à fase de entrada, mas o helper recusou
a roda em (400,300) por ausência de primeiro plano. O resultado original foi gravado como
`input-check-failed` pelo catch genérico. Essa recusa não prova falha funcional do renderer e
não reproduz a sequência completa de reentrada. Não foram removidas as guardas nem alterado
o resultado histórico para fazê-lo passar.

O catch agora usa `diagnostics.mjs`: as duas mensagens exatas de recusa por primeiro plano, na
primeira linha do stderr do helper, geram `inconclusive` e `reason: foreground-unavailable`.
Erros de asserção e outros erros de entrada continuam falhando como `input-check-failed`.
O código de saída permanece diferente de zero em ambos os casos; nenhum resultado aprova o gate.

Cinco testes Node passaram. Um controle negativo em cópia isolada, desativando o reconhecimento
das guardas, produziu duas falhas esperadas e três passes. A reprodução do stderr do artefato
real passou pela nova classificação e gerou `classification-replay.json` no diretório da tentativa;
é replay do diagnóstico, não uma nova execução física. Log negativo:
`target/project-browser-diagnostics-negative.log`.

A varredura automática E2E de `composition.mjs` ficou incompleta (exit 2): o scanner não conseguiu
estabelecer um diretório temporário confiável no Git Bash com Python Windows. A etapa de validação
do scanner usa verificações POSIX, incluindo `os.geteuid`. Nenhum resumo de varredura limpa foi
produzido ou inferido. Log: `target/project-browser-composition-review.log`. A revisão manual
confirmou a preservação das asserções, do exit code e da guarda de entrada; ela não substitui
a cobertura indisponível do scanner nem a prova física ainda pendente.

## Contexto de primeiro plano e eventos não explicados pelo roteiro

O helper `click-host.ps1` agora acrescenta um snapshot de handles/PIDs quando a guarda recusa
entrada, mantendo a mensagem original na primeira linha. Inclui a janela esperada, a janela
em primeiro plano, suas raízes, PID observado e o retorno de `SetForegroundWindow`. Não coleta
títulos, texto ou conteúdo de outras janelas. A verificação de primeiro plano e a recusa de
entrada permanecem obrigatórias, antes de mover o cursor e antes de enviar botões/roda.

O parser PowerShell passou. A tentativa física seguinte, `run-OSXMGJ`, não acionou a nova recusa:
falhou na asserção `overlay clears hover in both pages`, antes da chamada à primeira roda do
roteiro. No diagnóstico final, a primeira página tinha um evento de roda e a segunda tinha
cinco. O roteiro de `--pointer-only` ainda não havia enviado roda nessa fase. A origem desses
eventos não foi determinada; a tentativa não isola a falha da ponte e não aprova o gate.
Não foram relaxadas as asserções nem ocultados os eventos para obter um passe.

Artefatos: `target/project-browser-composition/run-OSXMGJ/`, incluindo `result.json`,
`input-diagnostics.json`, captura e log do host; saída em
`target/project-browser-pointer-focus-snapshot.log`. O host confirmou liberação nativa no
encerramento. Não houve coleta de um snapshot da guarda nessa execução, pois ela não recusou
entrada. Novas tentativas físicas precisam distinguir os eventos enviados pelo roteiro dos
demais eventos recebidos, ou usar um desktop de teste isolado; repetição neste estado não prova
uma causa no WebView2.

A classificação compartilhada também reconhece a recusa de primeiro plano do helper de teclado
(`type-host.ps1`). A suíte atual passou com seis testes Node, incluindo esse caso; isso evita
atribuir uma recusa de teclado a uma falha funcional da página. Não houve nova tentativa física
nem aprovação de teclado por essa alteração.
