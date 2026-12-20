# Spike: Figma Capture, modo responsivo e inspeção no navegador embutido

Data: 2026-12-01. Escopo: pesquisa somente leitura. Nenhum código foi alterado e nada do perfil do Opera foi lido.

## Verificado

Fontes oficiais consultadas:

- Figma Developer Docs, "Code to canvas": https://developers.figma.com/docs/figma-mcp-server/code-to-canvas/
- Figma Help Center, captura de página web: https://help.figma.com/hc/articles/40826832449303
- Figma Developer Docs, `generate_figma_design`: https://developers.figma.com/docs/figma-mcp-server/tools-and-prompts/
- Microsoft Learn, CDP em WebView2: https://learn.microsoft.com/en-us/microsoft-edge/webview2/how-to/chromium-devtools-protocol

Fatos confirmados nessas fontes:

1. A captura transforma uma página web já renderizada em camadas editáveis do Figma (Figma Design ou FigJam).
2. Existem três caminhos oficiais: extensão do Figma para Chrome, cópia de preview do Figma Make e Code to Canvas (MCP, ferramenta `generate_figma_design`).
3. Destinos da captura: arquivo novo, arquivo existente ou área de transferência. No caso da área de transferência, o usuário cola as camadas no canvas do Figma (a ajuda diz que "a captura mais recente fica na área de transferência"; se colar não funcionar, clicar no canvas ou recapturar).
4. A barra de captura oferece "Entire screen" (tela inteira) e "Select element" (elemento específico). Isso é o equivalente do popup do Opera descrito pelo usuário.
5. Para capturar um site ao vivo (não um app local), a documentação diz que o agente precisa de uma ferramenta como Playwright para adicionar o script de captura. Ou seja, o mecanismo é um script injetado na página.
6. Restrições oficiais: a extensão não roda em `chrome://`, Chrome Web Store e páginas privilegiadas. Limitações de fidelidade: animações pesadas em JS, `<canvas>` e listas virtualizadas podem sair imperfeitos; capturas não mapeiam para componentes ou estilos da biblioteca; variáveis só são vinculadas se a biblioteca com variáveis equivalentes existir no arquivo de destino.
7. Requisitos de plano: extensão em planos Professional ou superiores; Code to Canvas a partir de Starter, com limites de plano e assento. O servidor MCP remoto é `https://mcp.figma.com/mcp`.
8. WebView2: `CallDevToolsProtocolMethod` e `ICoreWebView2DevToolsProtocolEventReceiver` são a via oficial para usar CDP em recursos que o WebView2 não implementa nativamente. A Microsoft cita `Emulation.*` como exemplo (setGeolocationOverride). O CDP é mantido pelo Chromium, não pela equipe do WebView2.

Não encontrado nas fontes oficiais: URL do script de captura, nome da função de captura, parâmetros de hash, formato exato do conteúdo da área de transferência.

## Hipótese

Tudo abaixo NÃO foi verificado em fonte oficial.

- Resultados de busca de terceiros (Medium, skills.sh) mencionam um script `capture.js` do Figma e uma função `captureForDesign()` injetados via bookmarklet ou Playwright, com a promise às vezes não resolvendo mesmo com captura bem-sucedida. É material não oficial e pode mudar sem aviso.
- O "Figma Capture" do Opera provavelmente é a extensão do Figma ou um recurso equivalente, mas não confirmei a marca nem o texto "Abrir captura" em nenhuma fonte.
- O formato da área de transferência é provavelmente HTML (`text/html`) com metadados do Figma embutidos, que o Figma interpreta ao colar. Hipótese, requer inspeção empírica (colar num arquivo de teste e inspecionar a clipboard com um capture feito no Chrome).
- Reproduzir no WebView2: o script de captura roda no DOM da página, então em tese funciona em qualquer Chromium, inclusive WebView2. Duas formas de injetar: `Runtime.evaluate`/`Page.addScriptToEvaluateOnNewDocument` via CDP, ou `AddScriptToExecuteOnDocumentCreated`. Escrever na clipboard pode ser feito pelo host (Win32) em vez de `navigator.clipboard`, evitando exigência de gesto do usuário e permissão.
- O script depender de rede (carregar do domínio do Figma) e de CSP: páginas com CSP restritivo podem bloquear carga de script externo; injeção via CDP geralmente contorna `script-src` de página, mas fetch/XHR feitos pelo script ainda estariam sujeitos à CSP (`connect-src`).
- Alternativa sem depender do script do Figma: capturar via `DOMSnapshot.captureSnapshot` + estilos computados e gerar o próprio formato, mas o formato de colagem do Figma não é documentado, então isso é inviável sem engenharia reversa. Plano B realista: `Page.captureScreenshot` (PNG na clipboard, cola como imagem no Figma) e, para camadas editáveis, usar o fluxo oficial do MCP.

## Primitivas existentes

Arquivos lidos: `crates/warpui/src/windowing/winit/browser.rs`, `browser_host.rs` (apenas assinaturas), `browser_events.rs` (assinaturas e handlers), `browser_input.rs`/testes (não aprofundado).

Em `BrowserEnvironment`:
- `create(profile_dir, debug_port: Option<NonZeroU16>)`: perfil persistente compartilhado; porta de depuração remota opcional (`--remote-debugging-port`, 127.0.0.1), documentada como apenas para a sonda P0.
- `attach`, `attach_composed`, `attach_composed_hidden`: criam controller (normal ou composição DirectComposition).

Em `BrowserPage`:
- Navegação: `navigate(url)` (só http/https/about:blank), `reload`, `go_back`, `go_forward`, `stop`.
- Layout: `set_bounds`, `set_viewport(bounds, visible_bounds)`, `set_visible`, `is_composed`.
- Entrada: `send_mouse_input`, `focus`, `focus_parent`.
- DevTools: `open_dev_tools()` (chama `OpenDevToolsWindow`, janela DevTools nativa separada) e `async devtools_target_id()` (único uso atual de `CallDevToolsProtocolMethod`, com `Target.getTargetInfo` e parse do `targetId`).
- Ciclo de vida: `close`, `is_closed`, `observe_browser_exit`, `browser_process_id`.
- `finish_attach` desliga `AreHostObjectsAllowed` e `IsWebMessageEnabled` (sem ponte privilegiada para conteúdo remoto). CDP via `CallDevToolsProtocolMethod` é do lado do host e não é afetado por isso.

Eventos (`browser_events.rs`): `observe_navigation`/`navigate_observed` com handlers de `SourceChanged`, `DocumentTitleChanged`, `HistoryChanged`, `NavigationStarting`, `NavigationCompleted`.

Host (`browser_host.rs`): `prepare_page`, `complete_page`, `page(binding)`, `binding_for_tab`, `retire_page`, `collect_retired`; usa `devtools_target_id` para identidade e carrega `debug_port`.

Não existe: wrapper genérico de `CallDevToolsProtocolMethod`, `ICoreWebView2DevToolsProtocolEventReceiver`, `AddScriptToExecuteOnDocumentCreated`, `ExecuteScript`, acesso a clipboard, nem permissões (`PermissionRequested`).

## Lacunas e API proposta

Propostas mínimas, apenas texto (não aplicadas). Todas em `impl BrowserPage`, na STA do window, no mesmo padrão de `devtools_target_id`.

### 1. Primitiva genérica (base de tudo)

```rust
/// Chama um método CDP no alvo da página e devolve o JSON de resposta.
pub async fn cdp_call(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value>;

/// Assina um evento CDP (ex.: "Overlay.inspectNodeRequested"); o guard cancela no Drop.
pub fn cdp_subscribe(&self, event: &str) -> Result<CdpEventStream>;

pub struct CdpEventStream { /* ICoreWebView2DevToolsProtocolEventReceiver + token + canal */ }
impl CdpEventStream {
    pub async fn next(&mut self) -> Option<serde_json::Value>;
}
```
`devtools_target_id` passa a ser implementado sobre `cdp_call("Target.getTargetInfo", ...)`. Pré-requisito: `GetDevToolsProtocolEventReceiver(name)` + `add_DevToolsProtocolEventReceived`, e `Page.enable`/`DOM.enable`/`Overlay.enable` explícitos antes de assinar.

### 2. Responsivo (Emulation.setDeviceMetricsOverride)

```rust
pub struct DeviceMetrics { pub width: u32, pub height: u32, pub device_scale_factor: f32, pub mobile: bool }

pub async fn set_device_metrics(&self, metrics: Option<DeviceMetrics>) -> Result<()>;
// Some -> Emulation.setDeviceMetricsOverride (+ Emulation.setTouchEmulationEnabled se mobile,
//         opcional Emulation.setUserAgentOverride); None -> Emulation.clearDeviceMetricsOverride
```
Observação: o override muda o viewport lógico da página sem redimensionar o controller. A UI (barra de breakpoints, ex.: 375, 768, 1024, 1440, campo largura x altura) precisa centralizar a moldura no painel e ajustar `set_viewport`/mouse (as coordenadas de `send_mouse_input` precisam ser mapeadas se o conteúdo for menor que o controller).

### 3. Captura (Page.captureScreenshot)

```rust
pub enum CaptureRegion { Viewport, FullPage, Clip { x: f64, y: f64, width: f64, height: f64, scale: f64 } }

/// PNG em bytes (decodifica o base64 de `data`).
pub async fn capture_screenshot(&self, region: CaptureRegion) -> Result<Vec<u8>>;
```
Mapeia para `Page.captureScreenshot` (`format: "png"`, `captureBeyondViewport` para FullPage, `clip` com `scale`). Sem primitiva de clipboard hoje:

```rust
// Em crate separado/módulo de plataforma; Win32 OpenClipboard/SetClipboardData
pub fn set_clipboard_png(bytes: &[u8]) -> Result<()>;
pub fn set_clipboard_html(html: &str, text: &str) -> Result<()>;
```
Para o "Figma Capture" propriamente dito (camadas editáveis), faltam ainda:
```rust
pub async fn add_init_script(&self, source: &str) -> Result<InitScriptId>;   // Page.addScriptToEvaluateOnNewDocument
pub async fn evaluate(&self, expression: &str, await_promise: bool) -> Result<serde_json::Value>; // Runtime.evaluate
```

### 4. Inspeção (Overlay / DOM / CSS)

```rust
pub async fn set_inspect_mode(&self, enabled: bool) -> Result<()>;
// DOM.enable + Overlay.enable + Overlay.setInspectMode { mode: "searchForNode", highlightConfig }
// evento: Overlay.inspectNodeRequested { backendNodeId }

pub struct InspectedNode { pub backend_node_id: i64, pub tag: String, pub attributes: Vec<(String, String)>, pub box_model: Option<BoxModel> }
pub async fn describe_node(&self, backend_node_id: i64) -> Result<InspectedNode>;   // DOM.describeNode + DOM.getBoxModel
pub async fn computed_style(&self, backend_node_id: i64) -> Result<Vec<(String, String)>>; // DOM.pushNodesByBackendIdsToFrontend + CSS.getComputedStyleForNode
pub async fn matched_rules(&self, backend_node_id: i64) -> Result<serde_json::Value>;      // CSS.getMatchedStylesForNode
pub async fn highlight_node(&self, backend_node_id: Option<i64>) -> Result<()>;            // Overlay.highlightNode / hideHighlight
```
Caminho de menor custo: manter `open_dev_tools()` (já existe) como inspeção completa e só adicionar o seletor de elemento embutido depois. Nota: com a página em composição (DirectComposition), o overlay do Chromium é desenhado dentro do conteúdo web, então `Overlay.setInspectMode` deve aparecer sem trabalho extra (hipótese, validar).

## Riscos

- Dependência não oficial: o script de captura do Figma e a função `captureForDesign` não estão documentados nas fontes oficiais consultadas; podem mudar ou exigir sessão autenticada do Figma. Os termos de uso do script não foram verificados.
- Formato da clipboard indocumentado: reproduzir sem o script do Figma exige engenharia reversa.
- Superfície CDP ampla: expor `cdp_call` genérico a código remoto ou automação seria uma escalada de privilégio. Manter apenas no host, com lista de métodos permitidos (Emulation.*, Page.captureScreenshot, DOM/CSS/Overlay somente leitura) e sem repassar para a porta de depuração.
- `--remote-debugging-port` hoje é só para sonda P0; não usar em produção (qualquer processo local conecta).
- Emulação em página composta: o mapeamento de coordenadas do mouse (`send_mouse_input`) e o clip (`set_viewport`) precisam considerar o viewport emulado e o `device_scale_factor`.
- Páginas grandes: `captureBeyondViewport` pode estourar memória/limite de textura; limitar altura e escala.
- Captura de conteúdo autenticado do perfil persistente vai para a clipboard: tratar como dado sensível, com ação explícita do usuário.
- Planos do Figma: o usuário precisa de plano que suporte colar camadas capturadas (ver requisitos acima).
- Eventos CDP chegam em callbacks na STA: não bloquear a thread ao aguardar respostas (padrão `oneshot` já usado).

## Próximo passo menor

Implementar `cdp_call` (genérico, sobre `CallDevToolsProtocolMethod`, refatorando `devtools_target_id` para usá-lo) e `capture_screenshot(Viewport)` com teste unitário no estilo de `parse_target_id` (parse da resposta base64), mais um teste manual na sonda P0 que grava o PNG em disco. Isso valida o caminho CDP e entrega valor imediato (captura como imagem, colável no Figma) sem depender do script do Figma. Em paralelo e sem código: capturar uma página no Chrome com a extensão oficial do Figma, inspecionar o conteúdo da clipboard e registrar o formato real.
