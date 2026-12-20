# Gate de composição do navegador

Estado: **subprova visual aprovada no protótipo de composição, escala 100%**. O host HWND
original encobriu a sobreposição. Isso não aprova o gate completo de composição/entrada.
O smoke via CDP prova páginas e persistência de site, mas sua captura de página não inclui a
interface do host. A evidência abaixo usa captura física da janela.

O probe já implementa `--overlay-probe`. Depois do build, executar:

```powershell
cargo build -p warpui --example project_browser --features project-browser -j2
node script/project-browser/composition.mjs
node script/project-browser/composition.mjs --composed
```

O script usa perfil temporário próprio e página sintética local. Salva `host.png`, `host.log`
e `result.json` em `target/project-browser-composition/run-*`. `overlay-occluded` retorna código
1; `inconclusive` também retorna 1, mas não demonstra defeito do host. `overlay-visible` demonstra
somente a subprova visual. As imagens dos resultados abaixo foram inspecionadas.

O método original `attach` chama `CreateCoreWebView2Controller` em
`crates/warpui/src/windowing/winit/browser.rs`: usa hospedagem em HWND. O novo `attach_composed`
é experimental e usa CompositionController. A documentação Microsoft
distingue essa modalidade de visual hosting, que recebe uma árvore de composição e requer
encaminhamento de entrada pelo aplicativo:
[Windowed vs. Visual hosting](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/windowed-vs-visual-hosting).

A Microsoft documenta que o controle HWND pode encobrir elementos WPF, mesmo com z-order da UI
ajustado, e indica seu controle de composição para esse caso:
[WebView2 in WPF apps](https://learn.microsoft.com/en-us/microsoft-edge/webview2/platforms/wpf).
O documento descreve WPF; a falha do nosso host foi confirmada separadamente na captura real.

`ICoreWebView2CompositionController` conecta a webview a uma visual do host e oferece entrada
espacial, mantendo a interface de controller para limites, visibilidade e foco:
[API de composição](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2compositioncontroller).
Trocar apenas o construtor não entrega integração visual; é necessário integrar a árvore e os
eventos à renderização e à entrada do WarpUI.

## Resultado observado em 30/11/2026

| Host | Faixa no cabeçalho | Faixa sobre a página | Resultado |
| --- | --- | --- | --- |
| HWND original, `run-crNHLU` | Magenta | Verde da página | Sobreposição encoberta |
| Protótipo composto, `run-u21A7c` | Magenta | Magenta | Sobreposição visível |

Ambos os casos exibiram a página verde fora da faixa. A janela tinha 1280×800 pixels, escala 1.
Evidências: [HWND](evidence/windowed-overlay-occluded.png),
[composição](evidence/composed-overlay-visible.png) e os JSONs correspondentes em `evidence/`.
O controle HWND ocorreu antes da introdução do modo composto. Uma tentativa de repetir esse
controle no binário novo foi inconclusiva porque a janela não ficou em primeiro plano; não foi
contabilizada como aprovação ou falha do host.

O protótipo cria uma árvore DirectComposition compartilhada, com a superfície wgpu na visual
superior e as páginas na visual inferior. A superfície usa alpha premultiplicado. O probe deixa
a área do navegador transparente e pinta o cabeçalho/overlay; isso não implementa a abertura
de uma área transparente nos fundos já pintados da interface completa do app. Esse trabalho
continua necessário para o pane real.

Os smokes CDP de ambos os modos passaram: cookies/localStorage globais entre páginas, navegação
independente, persistência após reinício e comandos Playwright/CDP. Resultados em
`evidence/composed-smoke-result.json` e `evidence/windowed-regression-result.json`.

Ainda faltam encaminhamento completo de entrada, resize/clipping em uso, visibilidade,
múltiplas janelas, escala alternativa, IME e leitor de tela.
O probe agora encaminha cliques simples de botão esquerdo. O teste físico `run-8iuIEJ`, via
Win32 `SendInput`, confirmou roteamento para duas páginas distintas, coordenadas relativas
corretas e consumo de um clique pelo overlay sem chegar à página. Um clique no cabeçalho
também não chegou às páginas. Evidência: `evidence/composed-physical-input-result.json`.
Isso não implementa o viewport de produção, captura de arrasto fora da janela, modificadores,
outros botões, wheel ou cursor.

A ponte mais recente de hover/roda e sua falha reproduzida estão em
[input-gate.md](input-gate.md). O teste físico integrado atual não passou na reentrada do
ponteiro; as provas anteriores de composição e cliques não aprovam esse caso.

O teste `run-tGQrcZ` estendeu a prova física ao teclado. Cada página recebeu seu próprio texto;
clicar no cabeçalho ou no overlay devolveu as teclas à janela WarpUI, sem keydown na página.
Após voltar à primeira página, texto Unicode, Backspace, Tab entre controles e Enter em um
botão funcionaram. `BrowserPage::focus_parent` usa o HWND proprietário e verifica o foco
resultante; não ativa outra janela. Evidências: `evidence/composed-keyboard-result.json` e
`evidence/composed-keyboard.png`. O helper de teclado não modifica o foco e recusa entrada
se o probe não estiver em primeiro plano. Texto Unicode via SendInput não demonstra IME.
Continuam pendentes navegação por Tab para fora da webview, atalhos do terminal/navegador,
retorno de foco ao ocultar/destruir páginas e integração com a árvore de foco do pane real.
O contrato de foco do WebView2 está na
[referência oficial](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller).

## Prova necessária antes da interface completa

1. Adicionar ao probe um overlay WarpUI opaco que atravesse a área da página e um botão clicável
   dentro dessa sobreposição. A página sintética registra seus próprios cliques.
2. Capturar a janela real do host, incluindo a área da sobreposição. Captura CDP da página não
   serve como evidência desse caso. Confirmar a sobreposição visual e que seu clique chega ao
   botão WarpUI sem chegar à página.
3. Fechar o overlay, redimensionar a janela, alternar páginas visíveis e reabrir o overlay.
   Verificar clipping, alinhamento, foco e ausência de entrada na página oculta.
4. Repetir com escala de tela diferente quando houver monitor adequado; registrar a escala
   efetivamente exercitada. Testar teclado/IME e acessibilidade separadamente, com entrada real.
5. Se HWND não atender, experimentar CompositionController com integração real ao compositor.
   Se não houver caminho adequado, avaliar CEF conforme a especificação. Não concluir o gate
   com uma captura de página ou com uma simulação da interface do navegador.

Este documento não aprova um motor nem altera a decisão de implementação. Cookies/perfil,
ownership e persistência de metadados continuam independentes dessa decisão visual.
