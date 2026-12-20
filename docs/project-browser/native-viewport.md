# Viewport e clip nativo — 01/12/2026

O host Windows agora sincroniza o visual DirectComposition com a posição, tamanho e região
visível calculados pelo layout WarpUI. Isso complementa a abertura transparente da superfície
descrita em `native-surface.md`.

## Contrato implementado

- `BrowserPage::set_viewport(bounds, visible_bounds)` recebe retângulos lógicos relativos à janela
  pai. `None` representa ausência de região visível e solicita um clip nativo vazio; a geometria
  da página é mantida. O método exige hospedagem composta.
- A conversão física arredonda as bordas globais antes de calcular as coordenadas locais do clip.
  O clip é intersectado com a página. Escalas inválidas, números não finitos, tamanhos negativos
  e dimensões de página fora do intervalo físico são rejeitados antes de chamar o controlador.
- `BrowserInputSurface` aplica a geometria do filho e o clip herdado durante a pintura. O probe
  composto deixa de reposicionar essas páginas por coordenadas externas fixas a cada render.
- O visual armazena bounds e clip separadamente, aplica offset/clip na mesma atualização e evita
  commits repetidos quando os dois permanecem iguais.
- Uma falha na aplicação do viewport é reportada pelo callback da superfície, que solicita
  ocultação da página e interrompe sua pintura. Falhas COM/GPU não foram injetadas nesta prova.

## Ordem das páginas

A primeira prova com páginas sobrepostas falhou: a página azul cobria a verde (`run-PmJR8U`).
Isso revelou um erro anterior na inserção de irmãos. Com referência nula, `AddVisual` usa
`FALSE` para inserir acima dos irmãos existentes. A inserção foi corrigida e a nova página
passou a aparecer na frente, mantendo a superfície WarpUI acima do conjunto de páginas.
[Documentação primária da Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual-addvisual).

O teste anterior com páginas lado a lado não exercitava essa sobreposição. A asserção de cor
detectou o problema; não foi relaxada para obter aprovação.

## Prova visual

Comando: `node script/project-browser/composition.mjs --composed --native-clip`.

O modo usa uma página azul atrás de uma verde, um ancestral WarpUI de 640×600 e um fundo de UI
preto com alpha 128. O cabeçalho permanece opaco. O teste não injeta entrada física e rejeita
a combinação desse modo com `--input` ou `--pointer-only`.

Resultado aprovado: `target/project-browser-composition/run-ayvXa5/`, com captura inspecionada:

| Observação | Resultado |
| --- | --- |
| Viewport DOM da página verde | 1280×736, preservado apesar do clip |
| Página dentro do clip | `[0,200,0]` |
| Fora do clip à direita | `[0,0,127]`, página azul através da UI semitransparente |
| Fora do clip abaixo | `[0,0,127]` |
| Overlay WarpUI sobre a página | `[255,0,255]` |

O viewport DOM completo impede que um redimensionamento da página substitua o recorte pretendido.
As cores externas verificam tanto a ausência de verde fora da região visível quanto a preservação
da UI semitransparente fora da abertura. A prova usa captura da janela real, pois screenshots do
conteúdo via CDP não demonstram o clip aplicado pelo compositor do sistema.

## Validação e limites

Passaram 16 testes de browser/host, incluindo três novos testes de viewport, build do exemplo e
Clippy de biblioteca/testes/exemplo com `-D warnings`. Smoke composto `run-dNRwx3` passou para
cookies/localStorage compartilhados, persistência no reinício, navegação independente e alvos CDP.
As guardas de CLI foram verificadas com combinações inválidas, antes de abrir janelas.

Logs locais têm prefixo `target/project-browser-viewport-`: `tests-final.log`, `probe-build.log`,
`visual-final.log`, `smoke.log`, `clippy.log` e os controles negativos de CLI. O scanner E2E ficou
incompleto com exit 2 pela ausência de diretório temporário confiável no ambiente Git Bash/Python
Windows (`e2e-review.log`); não existe aprovação automática dessa varredura. A revisão manual
verificou os asserts de cor/dimensão, espera de prontidão, saída de falha e isolamento dos modos.

Os cinco arquivos Rust e o script JS foram formatados ao final. Não houve testes/lint após isso.
O exemplo e o modo de prova foram alterados, mas o aplicativo completo não foi recompilado nesta
etapa, que não alterou seu código de coordenador.

A prova física é estática em Windows/DX12, 1280×800 e escala 1. Testes unitários cobrem geometria
fracionária e clip vazio; não substituem execução real com outro DPI, redimensionamentos repetidos,
entrada/foco/captura de botões, IME, acessibilidade, falhas COM/GPU ou movimentação entre janelas.
O gate de entrada física anterior permanece aberto. A perda intermitente anterior de localStorage
também não tem causa confirmada; o smoke desta etapa não demonstra sua correção.

A pane real, navegação/fechamento duráveis, eventos nativos e gateway/CLI/MCP/Settings permanecem
pendentes. A escolha final do motor continua condicionada aos gates da especificação. Nenhuma
instalação do Kikito, sessão do Opera ou perfil pessoal foi alterado.
