# Região nativa sobre fundo opaco — 01/12/2026

O probe anterior deixava a área abaixo do cabeçalho transparente. Isso demonstrava a ordem entre
webview e overlay, mas não provava a abertura da região do navegador sobre o fundo opaco usado
pelo aplicativo. A implementação agora oferece essa operação explicitamente na cena WarpUI.

## Implementação

- `Scene::start_native_surface_layer` cria uma camada com o retângulo nativo, intersecta o clip
  herdado e registra a região visível para hit testing.
- O renderer WGPU limpa o RGBA dessa região antes de desenhar o conteúdo da camada, usando
  substituição de cor/alpha. O pipeline correspondente é criado somente no primeiro uso.
- O scissor limita a limpeza ao retângulo, ao clip da camada e ao tamanho da superfície.
  Regiões que arredondam para zero pixels são ignoradas; não reutilizam o scissor anterior.
- `BrowserInputSurface` abre essa camada ao pintar uma página visível. As demais camadas e
  overlays continuam sendo desenhados pela ordenação existente da cena.
- O probe usa agora fundo preto totalmente opaco em ambos os modos de hospedagem.

A navegação, fechamento e seleção ainda precisam das operações duráveis do coordenador. Esta
alteração de renderização é um requisito da pane, não a implementação da pane completa.

## Validação

- Seis testes de cena passaram, incluindo clip herdado, superfície fora do clip, cobertura de
  eventos, restauração da camada ativa e overlay acima da região nativa.
- Dois testes do renderer passaram para arredondamento de bordas e descarte de scissors vazios.
- Treze testes existentes de browser/host/input passaram usando o harness recém-compilado.
- O exemplo foi compilado. Clippy de core lib/testes e WarpUI lib/testes/exemplo passou com
  `-D warnings`. Os sete arquivos Rust foram formatados por último; não houve testes/lint depois.
- Prova visual Windows/DX12: `run-UKsmzZ`, captura 1280×800, escala 1. A página verde ficou visível
  sobre o fundo opaco e o overlay magenta ficou acima dela. Pixels de referência: página
  `[0,200,0]`, overlay sobre a página `[255,0,255]`. A captura real foi inspecionada.
- Smoke composto `run-RFKBFs` passou: cookies/localStorage compartilhados, persistência após
  reinício, navegação independente, comandos Playwright/CDP e identidade de alvos.

Logs: `target/project-browser-surface-core-tests.log`, `surface-renderer-tests.log`,
`surface-browser-tests.log`, `surface-probe-build.log`, `surface-core-clippy.log`,
`surface-platform-clippy.log`, `surface-composition.log` e `surface-smoke.log`, todos com o
prefixo `project-browser-` no nome. A primeira compilação apontou acesso ao campo privado de
`Layer`; a construção foi corrigida para usar `Layer::default()` antes da validação acima.

## Limites

A prova visual usa conteúdo sintético no probe, não a workspace real. Ela não aprova entrada
física, DPI alternativo, IME, acessibilidade, crash de GPU ou OAuth. A perda intermitente anterior
de localStorage continua sem causa confirmada; um smoke verde não encerra essa investigação.

O clip demonstrado pelos testes de cena e renderer limita a abertura na superfície WarpUI.
Na etapa descrita aqui, o visual DirectComposition ainda usava o clip da página completa. Esse
ponto foi tratado posteriormente em [native-viewport.md](native-viewport.md), incluindo prova com
UI semitransparente. A integração da pane real, visibilidade entre panes e movimentação entre
janelas continuam pendentes.

O renderer comum foi alterado, mas somente Windows foi executado localmente. Não houve execução
cloud ou multiplataforma; `oz-dev` está indisponível e o código permanece no checkout local.
O aplicativo instalado e o Opera não foram alterados.
