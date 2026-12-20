# Identidade nativa para coordenar abas e automação

`BrowserPage::devtools_target_id` consulta `Target.getTargetInfo` pelo próprio controller,
via `CallDevToolsProtocolMethod`. A resposta deve conter um target ID não vazio; resposta
ausente ou malformada causa erro, sem procurar outra página pela URL. A operação funciona
sem configurar uma porta de depuração no ambiente.

O contrato é documentado nas referências de
[WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2#calldevtoolsprotocolmethod)
e [CDP Target](https://chromedevtools.github.io/devtools-protocol/tot/Target/#method-getTargetInfo).

São identidades diferentes: `BrowserTabId` é a identidade persistida do Kikito; target ID
identifica a página viva no motor. O modelo agora registra esse vínculo com uma geração de
criação e invalida tickets/eventos antigos, conforme [runtime-bindings.md](runtime-bindings.md).
Ainda falta integrar o lifecycle nativo ao coordenador do aplicativo e drenar I/O já emitido.

O probe agora imprime um vínculo entre índice de projeto sintético, session ID, tab ID e target
ID. Não segura um empréstimo RefCell enquanto aguarda o callback nativo. O smoke resolve as
páginas Playwright por esses IDs e compara-os com `/json/list`; a URL só indica prontidão da
navegação, não qual página pertence ao projeto. Os projetos do probe continuam sendo sintéticos.

## Evidência em 30/11/2026

- Smoke composto `run-dsQBzD` e HWND `run-HXXJlx` passaram. Incluem cookies/localStorage
  compartilhados, navegação independente, reinício com perfil persistente, comandos CDP e
  uma terceira abertura com duas abas de URL idêntica.
- Nessa terceira abertura, os IDs distinguiram as páginas, uma alteração de DOM em uma delas
  não chegou à outra e a navegação de uma página preservou o vínculo exercitado no teste.
  Isso não comprova recuperação após crash ou recriação de controller.
- `identity-no-port.ps1` passou em `5834ac5d5b914617b96a65338649d285`: dois controllers com
  `about:blank`, dois target IDs distintos, sem argumento de porta e sem listener TCP do
  processo do navegador no momento verificado. Host e runtime fecharam normalmente.
- Os 13 testes filtrados de `warpui` passaram, incluindo dois novos testes do parser de target
  ID. Clippy de lib, testes e exemplo passou com `-D warnings`.

Resultados em `evidence/target-identity-*.json`. Logs em
`target/project-browser-target-identity-{composed-smoke,windowed-smoke,no-port-final,unit-tests,clippy}.log`.

Isso fornece uma base para o vínculo de runtime. Não implementa o gateway CDP com escopo,
credenciais, leases, filtragem de eventos/sessões nem o CLI/MCP. A porta crua continua sendo
uma facilidade explícita dos probes. O gate físico de entrada permanece aberto em
[input-gate.md](input-gate.md), assim como OAuth e os outros gates da especificação.
