# Contrato nativo de popups — preparação do gate OAuth

A documentação Win32 de `ICoreWebView2NewWindowRequestedEventArgs` exige que o destino de
`NewWindow` use o mesmo ambiente e perfil da origem e ainda não tenha sido navegado. O deferral
permite concluir a criação depois do callback. A atribuição nativa fornece o `WindowProxy`
da janela solicitada; abrir apenas outra URL não demonstra esse vínculo.

Fonte primária:
[referência Microsoft de NewWindowRequested](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2newwindowrequestedeventargs?view=webview2-1.0.3967.48).

## Consequência no código atual

- `BrowserEnvironment::finish_attach`, em `crates/warpui/src/windowing/winit/browser.rs`, chama
  `page.navigate(url)` antes de devolver a página. Esse caminho precisa de uma variante de
  criação sem navegação para servir como destino nativo de um popup.
- O callback do RustChrome em `crates/rc-windows/src/app.rs` marca o pedido como tratado e abre
  a URI em outra aba. Não deve ser transportado como implementação do gate de `window.opener`.
- O contrato descreve substituição do conteúdo web durante a atribuição. Portanto, a identidade
  CDP deve ser reconfirmada após essa etapa; não há prova de que o ID consultado antes seja
  suficiente. Isso é uma decisão de validação derivada do contrato, não uma medição de troca de ID.

## Integração que ainda precisa ser implementada

Reter args/deferral na STA e encaminhar o pedido com o binding da origem. O coordenador deve
resolver projeto/grupo, confirmar os metadados e criar um controlador ainda não navegado no
ambiente compartilhado. Só depois deve atribuí-lo ao pedido nativo e concluir o deferral.
A identificação CDP, a publicação do controlador e os callbacks tardios precisam passar pela
validação de geração. Exclusão de projeto, cancelamento e descarte devem concluir o pedido
e liberar controladores sem apagar os dados globais de navegação.

A prova deve verificar `window.opener`, comunicação de ida e volta, redirecionamento, fechamento
do popup, perfil compartilhado e identidade do target com uma fixture local. Isso prepara o
gate de OAuth, mas não aprova por si só login Google/Facebook. Nenhum suporte a popup está
implementado por este documento.
