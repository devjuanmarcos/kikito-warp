# Lacunas de entrada da pane do navegador

Status em 01/12/2026: **investigação e desenho; nada aqui está implementado ou medido**. Nenhum
`cargo` foi executado e nenhum `.rs` foi alterado. As linhas citadas valem para o checkout atual
(com alterações locais não commitadas).

Convenção usada em todo o documento:

- **[FATO-DOC]** — afirmação lida na referência da Microsoft (link ao lado).
- **[FATO-CÓDIGO]** — lido no código deste repositório (arquivo:linha).
- **[HIPÓTESE]** — inferência ainda não demonstrada; precisa de prova no probe antes de virar premissa.

Ordem recomendada de implementação: **4 (cursor) → 3 (botão direito) → 1 (atalhos) → 2 (popups)**.
Justificativa na última seção.

## Base comum

- **[FATO-CÓDIGO]** O workspace fixa `webview2-com = 0.39.1` (`crates/warpui/Cargo.toml:227`,
  `Cargo.lock`). Os bindings desse crate (`webview2-com-sys-0.39.1/src/bindings.rs`) já expõem tudo
  o que este documento usa: `ICoreWebView2AcceleratorKeyPressedEventArgs2`,
  `ICoreWebView2Settings3`, `ICoreWebView2NewWindowRequestedEventArgs2/3`,
  `ICoreWebView2WindowFeatures`, `ICoreWebView2_11` (`add_ContextMenuRequested`),
  `add_CursorChanged`/`Cursor`/`SystemCursorId`, `COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_*`,
  `..._MIDDLE_BUTTON_*`, `..._X_BUTTON_*`. Os wrappers de callback também existem em
  `webview2-com-0.39.1/src/callback.rs`: `AcceleratorKeyPressedEventHandler`,
  `NewWindowRequestedEventHandler`, `CursorChangedEventHandler`,
  `ContextMenuRequestedEventHandler`, `FocusChangedEventHandler`, `MoveFocusRequestedEventHandler`.
  Não é preciso subir a versão do crate.
- **[FATO-CÓDIGO]** Nenhum desses handlers está registrado hoje. Busca por `AcceleratorKey`,
  `NewWindowRequested`, `CursorChanged`, `ContextMenuRequested`, `WindowCloseRequested`,
  `NotifyParentWindowPositionChanged`, `SetCapture` e `RIGHT_BUTTON` em `crates/warpui/src`,
  `crates/warpui/examples` e `app/src/browser` não retorna nada.
- **[FATO-CÓDIGO]** O padrão existente para eventos nativos é `BrowserNavigationObserver`
  (`crates/warpui/src/windowing/winit/browser_events.rs:126-156`): handler COM na STA, estado em
  `Rc<RefCell<..>>`, canal `mpsc` para acordar o consumidor assíncrono e `remove_*` dos tokens no
  `Drop`. Os quatro desenhos abaixo reutilizam esse padrão; ele também evita o ciclo
  controller → handler → página → controller.
- **[FATO-DOC]** Em hospedagem visual, só a entrada **espacial** (mouse, toque, caneta) precisa ser
  roteada pelo app; a página recebe teclado pelo foco.
  [Windowed vs. Visual hosting](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/windowed-vs-visual-hosting)

---

## 1. Atalhos do app quando a página tem o foco

### Verificado em fonte

- **[FATO-DOC]** `AcceleratorKeyPressed` dispara quando uma tecla aceleradora é pressionada **ou
  solta** com o WebView focado. É aceleradora se Ctrl ou Alt estiver pressionado, ou se a tecla
  não mapear para um caractere. Shift sozinho nunca é; `Escape` sempre é. Auto-repetição também
  dispara e deve ser filtrada por `KeyEventLParam`/`PhysicalKeyStatus`.
  [ICoreWebView2Controller::add_AcceleratorKeyPressed](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller#add_acceleratorkeypressed)
- **[FATO-DOC]** Modo com janela: handler síncrono, processo do navegador bloqueado, chamadas COM
  de saída falham com `RPC_E_CANTCALLOUT_ININPUTSYNCCALL`. Modo **windowless**: handler assíncrono;
  novas entradas não chegam ao navegador até o handler retornar ou `Handled()` ser chamado, mas o
  processo não fica bloqueado e COM de saída funciona. A recomendação é chamar `Handled(TRUE)` o
  mais cedo possível. O exemplo oficial marca `Handled`, filtra `WasKeyDown` e executa a ação
  **de forma assíncrona** (`RunAsync`). (mesma página)
- **[FATO-DOC]** `Handled = TRUE` impede a ação padrão; a propagação para e **o conteúdo web não
  recebe a tecla**. Ordem: (1) `AcceleratorKeyPressed`, (2) aceleradores do navegador, (3) conteúdo
  web. `VirtualKey` é um `VK_*`; os modificadores devem ser lidos com `GetKeyState(VK_CONTROL)` /
  `GetKeyState(VK_MENU)`.
  [EventArgs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2acceleratorkeypressedeventargs),
  [EventArgs2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2acceleratorkeypressedeventargs2)
- **[FATO-DOC]** `IsBrowserAcceleratorKeyEnabled = FALSE` (Args2, SDK 1.0.2210.55) pula apenas o
  passo 2 para **aquela** tecla; a página continua recebendo. `AreBrowserAcceleratorKeysEnabled`
  (Settings3) desliga o conjunto (Ctrl+F/F3, Ctrl+P, Ctrl+R/F5, zoom, Ctrl+Shift+C/F12,
  Back/Forward/Search), **não** desliga Home/End/PageUp/PageDown, Ctrl+X/C/V, Ctrl+A, Ctrl+Z, e
  **não afeta o disparo do evento**.
  [ICoreWebView2Settings3](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings3)
- **[FATO-DOC]** `MoveFocusRequested` dispara quando o usuário tenta sair do WebView com Tab; o foco
  ainda não mudou nesse momento. `AllowHostInputProcessing` (ControllerOptions4) **não tem efeito em
  hospedagem visual** — não é alternativa aqui.
  [ICoreWebView2ControllerOptions4](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controlleroptions4)
- **[HIPÓTESE]** "windowless" na referência equivale ao controller de composição criado por
  `CreateCoreWebView2CompositionController`. A página não usa o termo "composition"; a equivalência
  é a leitura natural, mas deve ser confirmada medindo se o handler roda dentro do `DispatchMessage`
  de uma tecla (síncrono) ou depois.

### O que o código faz hoje

- **[FATO-CÓDIGO]** O foco vai para a página em `BrowserPage::focus`
  (`browser.rs:459-466`, `MoveFocus(PROGRAMMATIC)`), chamado no clique encaminhado
  (`browser_input.rs:206-208`), e volta com `focus_parent` (`browser.rs:469-485`, `SetFocus` no
  HWND do host) em clique fora (`browser_input.rs:234-236`), ao ocultar (`browser.rs:399-402`), ao
  fechar (`browser.rs:328-332`) e ao focar a barra de endereço
  (`app/src/browser/view.rs:646-656`).
- **[FATO-CÓDIGO]** O WarpUI só recebe teclas por `WindowEvent::KeyboardInput` do winit
  (`event_loop/mod.rs:1279`), convertido em `Event::KeyDown` por `convert_keyboard_input_event`
  (`event_loop/key_events.rs:59-153`) e despachado por
  `self.callbacks.for_window(window).dispatch_event(event)` (`event_loop/mod.rs:1089-1108`), que
  chega ao matcher de keybindings (`warpui_core/src/core/app.rs:2194`). Com o foco Win32 fora do
  HWND do host, esse caminho não é exercitado; não há outro.
- **[FATO-CÓDIGO]** O `Keystroke` é montado a partir de `window_state.modifiers` do winit
  (`key_events.rs:128-135`). Os nomes de tecla esperados pelo keymap estão em `convert_key`
  (`key_events.rs:213+`): `"tab"`, `"escape"`, `"f12"`, letras em minúscula etc. `Keystroke` deriva
  `Eq + Hash` (`warpui_core/src/keymap.rs:320-328`), então serve de chave em `HashSet`.
- **[FATO-CÓDIGO]** `WindowEvent::Focused(false)` agenda `ActiveWindowChanged`/`FocusOut`
  (`event_loop/mod.rs:1333-1361`).
- **[HIPÓTESE]** Quando o foco entra no WebView, o HWND do host recebe `WM_KILLFOCUS` e o winit
  emite `Focused(false)`; o WarpUI passaria a tratar a janela como inativa enquanto o usuário
  digita na página. Não foi medido. Afeta também o item 4 (ver lá).

### Desenho proposto

Decisão **síncrona** no handler (lista fechada), entrega **assíncrona** ao app (igual ao exemplo
oficial). O handler nunca toca `AppContext`.

Novo módulo `crates/warpui/src/windowing/winit/browser_keys.rs` (+ `browser_keys_tests.rs`):

```rust
/// Destino de uma tecla aceleradora enquanto a página tem o foco.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserAcceleratorRoute {
    /// A página e o navegador tratam normalmente.
    Page,
    /// A página recebe a tecla, mas o recurso embutido do navegador não roda.
    PageOnly,
    /// O host consome; a página não vê a tecla.
    Host,
}

/// Conjunto fechado, substituível quando o keymap do usuário muda.
#[derive(Clone, Default)]
pub struct BrowserAcceleratorPolicy {
    host: HashSet<Keystroke>,
    page_only: HashSet<Keystroke>,
}

impl BrowserAcceleratorPolicy {
    pub fn new(host: impl IntoIterator<Item = Keystroke>,
               page_only: impl IntoIterator<Item = Keystroke>) -> Self;
    pub fn route(&self, keystroke: &Keystroke) -> BrowserAcceleratorRoute;
}

pub struct BrowserAcceleratorObserver { /* controller, token, receiver */ }

impl BrowserAcceleratorObserver {
    /// Próximo atalho consumido pelo host, já sem auto-repetição.
    pub async fn next(&mut self) -> Option<Keystroke>;
    pub fn set_policy(&self, policy: BrowserAcceleratorPolicy);
}

impl BrowserPage {
    pub fn observe_accelerators(&self, policy: BrowserAcceleratorPolicy)
        -> Result<BrowserAcceleratorObserver>;
}

/// `None` para teclas que o keymap do WarpUI não nomeia.
fn keystroke_from_virtual_key(virtual_key: u32, modifiers: ModifierKeys) -> Option<Keystroke>;
```

Regras do handler:

1. Ignorar `KEY_UP`/`SYSTEM_KEY_UP`.
2. Ler modificadores com `GetKeyState` (recomendação da referência), **não** do estado do winit,
   que não é atualizado sem foco. Se `VK_RMENU` estiver pressionado (AltGr = Ctrl+Alt no Windows),
   rota `Page` sempre — mesma guarda de `key_events.rs:103-116`.
3. `Host` → `SetHandled(true)` imediatamente; enviar ao canal só se `!WasKeyDown`.
   `PageOnly` → `cast::<..Args2>()` e `SetIsBrowserAcceleratorKeyEnabled(false)`.
   `Page` → retornar sem tocar em nada.

Reinjeção no WarpUI — duas opções:

- **A (recomendada):** novo `CustomEvent::BrowserAccelerator { window_id: WindowId, keystroke:
  Keystroke }` em `winit/app.rs`, tratado no laço ao lado de `NotificationClicked`
  (`event_loop/mod.rs:794`), que chama
  `self.callbacks.for_window(window).dispatch_event(Event::KeyDown { keystroke, chars:
  String::new(), details: KeyEventDetails::default(), is_composing: false })`. É o mesmo caminho de
  uma tecla real (presenter → cadeia de responders → keymap), sem lógica paralela. Pendência de
  encanamento: `Window` não guarda o `EventLoopProxy` (ele vive em `WindowManager`,
  `window.rs:79-82`, e em `AppDelegate`, `delegate.rs:225`); o app consome o observador no
  `foreground_executor` e posta o evento por uma API do delegate, ou `Window` passa a guardar um
  clone do proxy sob `cfg(feature = "project-browser")`.
- **B (alternativa):** o app chama `AppContext::dispatch_keystroke(window_id, responder_chain,
  keystroke, false)` (`warpui_core/src/core/app.rs:274-283`). Não passa por `Event::KeyDown`, logo
  elementos que tratam tecla diretamente não veem; usar só se A esbarrar no encanamento.

No app (`app/src/browser/`): o coordenador mantém um observador por binding, como já faz para
navegação (`events.rs:33-100`), e monta a política a partir do keymap vigente. Antes de despachar
um atalho `Host`, chamar `page.focus_parent()` — atalhos como Ctrl+L, Ctrl+T e os globais do
terminal movem o foco do WarpUI para fora da página, e o foco Win32 tem de acompanhar.

Lista `Host` mínima (v1): `ctrl-t`, `ctrl-w`, `ctrl-shift-t`, `ctrl-l`, `ctrl-tab`,
`ctrl-shift-tab`, `f12` (o host já tem `open_dev_tools`, `browser.rs:517-520`), mais os bindings de
nível workspace que o app declarar (paleta de comandos, navegação entre panes, alternar a pane do
navegador). A lista vem do keymap do usuário, não de constantes no host.

`PageOnly` sugerido: `ctrl-shift-c` (DevTools embutido, se o host for o único dono do DevTools) e
`ctrl-p` enquanto não houver decisão de produto sobre impressão.

**Nunca interceptar** (rota `Page`): qualquer tecla sem Ctrl/Alt que dispare o evento por não
gerar caractere (setas, Enter, Backspace, Delete, Tab, Shift+Tab, Home/End, PageUp/PageDown, Esc,
F-keys fora da lista); `ctrl-c/v/x/a/z/y`; `ctrl-f`/`f3`; `ctrl-r`/`f5`; zoom (`ctrl-+`, `ctrl--`,
`ctrl-0`); `alt-left`/`alt-right`; combinações com AltGr; teclas de sistema (`alt-f4`, `alt-space`).
Digitação normal nem chega ao handler.

### Riscos

- Bloquear a entrada do navegador se o handler demorar: por isso a decisão é um lookup em
  `HashSet` e nada mais.
- Reentrância: o handler roda dentro do bombeamento de mensagens; tocar `AppContext` ali pode
  encontrar o app emprestado. Só canal.
- Estado de modificadores do winit desatualizado quando o foco volta ao host com Ctrl ainda
  pressionado (**[HIPÓTESE]**; testar Ctrl+L seguido de digitação imediata).
- `ctrl-r`/`f5`/`alt-left` tratados pela página contornam `navigate_project_tab`
  (`operations.rs:76-85`, "intenção humana revoga o controle do agente"). O observador de navegação
  ainda vê o evento, mas a revogação de lease não acontece. Decidir se viram `Host` roteado pelo
  coordenador.
- Sites que usam Ctrl+W/Ctrl+T/Ctrl+L perdem essas teclas — mesmo comportamento de um navegador.
- `alt-f4` com foco na página: **[HIPÓTESE]** de que o WebView repassa ao pai quando não tratado;
  testar antes de assumir.
- Sair da página com Tab (`MoveFocusRequested`) não é coberto aqui; sem handler, o foco fica preso.

### Como testar no probe

- `probe.rs`: nova flag `--accelerators` que registra `observe_accelerators` com uma política fixa e
  imprime `Browser probe accelerator: <keystroke>` (mesmo estilo de `Browser probe overlay clicked`,
  `probe.rs:579`).
- `script/project-browser/type-host.ps1`: hoje aceita só `-Text` ou `-Key` em
  `{H,O,Tab,Backspace,Enter}`. Acrescentar `-Chord` (ex.: `Ctrl+T`, `Ctrl+Shift+T`, `Ctrl+C`, `F12`)
  via `SendInput`, mantendo a guarda de primeiro plano.
- `composition.mjs --composed --input`: a fixture ganha um listener `keydown` que grava as teclas.
  Asserções: (a) clicar no `<input>` da página, enviar `Ctrl+T` → linha do probe presente e
  **nenhum** `keydown` de `t` no DOM; (b) `Ctrl+C` → `keydown` no DOM e nenhuma linha do probe;
  (c) texto simples altera o valor do input; (d) segurar `Ctrl+Tab` produz uma única linha
  (auto-repetição filtrada); (e) `Ctrl+Shift+C` com `PageOnly` → `keydown` no DOM e nenhuma janela
  de DevTools.
- Unitário sem WebView: `keystroke_from_virtual_key` e `BrowserAcceleratorPolicy::route`, incluindo
  AltGr.

---

## 2. Novas janelas e popups

### Verificado em fonte

- **[FATO-DOC]** `NewWindowRequested` dispara quando o conteúdo pede nova janela. Se nem `Handled`
  nem `NewWindow` forem definidos, **o conteúdo abre em uma janela popup**. Sem deferral, os
  scripts que pediram a janela ficam bloqueados até o handler retornar; com deferral, até ele ser
  concluído ou `NewWindow` ser definido.
  [ICoreWebView2::add_NewWindowRequested](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2#add_newwindowrequested)
- **[FATO-DOC]** `put_NewWindow`: o WebView alvo vira o `WindowProxy` devolvido ao script que abriu.
  Deve estar no **mesmo Environment e mesmo perfil** e **não pode ter sido navegado**. Não usar
  métodos que naveguem ou toquem o DOM até o conteúdo alvo carregar. Mudanças de `Settings` devem
  ser feitas **antes** de `put_NewWindow`. Depois de definido, o conteúdo web subjacente é
  **substituído** e não pode ser trocado. `AddScriptToExecuteOnDocumentCreated` antes;
  `add_WebResourceRequested` depois.
  [NewWindowRequestedEventArgs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2newwindowrequestedeventargs)
- **[FATO-DOC]** `put_Handled(TRUE)` sem `NewWindow`: nenhum conteúdo carrega e o `WindowProxy`
  devolvido é de um objeto de janela de teste (o opener não fica ligado a nada real).
  `GetDeferral`: enquanto adiado, o opener recebe um `WindowProxy` de janela ainda não navegada,
  que navega quando o deferral é concluído. `IsUserInitiated`: o bloqueador de popups do Edge está
  **desligado** no WebView2; cabe ao app usar esse flag. `WindowFeatures` traz posição e tamanho
  pedidos. (mesma página)
- **[FATO-DOC]** `Name` (Args2) é vazio para `target=_blank` e para Ctrl+clique; preenchido para
  `window.open(url, nome)` e `<a target="nome">`. `OriginalSourceFrameInfo` (Args3) identifica o
  frame de origem.
  [Args2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2newwindowrequestedeventargs2),
  [Args3](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2newwindowrequestedeventargs3)
- **[FATO-DOC]** `WindowCloseRequested` dispara em `window.close()`; o app deve fechar o WebView.
  [ICoreWebView2::add_WindowCloseRequested](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2#add_windowcloserequested)

### O que o código faz hoje

- **[FATO-CÓDIGO]** Sem handler de `NewWindowRequested`. Pela referência, `target=_blank`,
  `window.open` e Ctrl+clique abrem hoje uma **janela popup do próprio WebView2**, fora do WarpUI,
  sem aba, sem binding no modelo e sem identidade CDP rastreada. **[HIPÓTESE]** até ser observado
  no probe (a consequência decorre do texto, mas não foi vista).
- **[FATO-CÓDIGO]** `finish_attach` aplica `SetAreHostObjectsAllowed(false)` e
  `SetIsWebMessageEnabled(false)` e **sempre navega** (`browser.rs:253-259`); `navigate` só aceita
  `http`, `https` e `about:blank` (`browser.rs:345-353`). Não existe criação sem navegação — já
  apontado em `popup-contract.md`.
- **[FATO-CÓDIGO]** `NativeBrowserRuntime::prepare_page` lê a URL do modelo e chama
  `attach_composed_hidden(parent, bounds, &url)`, depois consulta `devtools_target_id` e só então
  `complete_page` faz `bind_runtime` (`browser_host.rs:60-161`).
- **[FATO-CÓDIGO]** `BrowserCoordinator::open_project_tab(owner, url, ctx)`
  (`app/src/browser/operations.rs:50-65`) grava metadados primeiro e confirma depois
  (`start_metadata_operation`, `operations.rs:165-199`). Só **uma** operação de metadados pode estar
  pendente: `ensure_metadata_available` devolve erro enquanto `pending_metadata` existir
  (`operations.rs:112-121`). O comentário da função a declara ponto de entrada confiável da GUI.
- **[FATO-CÓDIGO]** A view abre aba no grupo corrente com `self.owner` (`view.rs:225-231`).

### Desenho proposto

Um caminho só, o que preserva `window.opener` (deferral + controller não navegado +
`put_NewWindow`), com rejeição explícita quando não puder ser cumprido. O atalho "marcar `Handled`
e abrir a URL em outra aba" **quebra o opener** por definição (ver `put_Handled` acima) e só serve
de degradação consciente.

Host (`crates/warpui/src/windowing/winit/browser_popups.rs`):

```rust
/// Pedido retido na STA. Largar sem decidir equivale a `reject`.
pub struct BrowserPopupRequest {
    pub uri: String,
    pub name: String,
    pub user_initiated: bool,
    /// Tamanho pedido por `window.open`, em pixels físicos, quando informado.
    pub requested_size: Option<(u32, u32)>,
    // args: ICoreWebView2NewWindowRequestedEventArgs, deferral: ICoreWebView2Deferral
}

impl BrowserPopupRequest {
    /// `target` precisa vir de `attach_composed_unnavigated` no mesmo ambiente.
    pub fn accept(self, target: &BrowserPage) -> Result<()>;
    /// Nenhuma janela é aberta; o opener recebe um proxy sem conteúdo.
    pub fn reject(self) -> Result<()>;
}

pub struct BrowserPopupObserver { /* webview, token, receiver */ }
impl BrowserPopupObserver {
    pub async fn next(&mut self) -> Option<BrowserPopupRequest>;
}

impl BrowserPage {
    pub fn observe_popups(&self) -> Result<BrowserPopupObserver>;
    pub fn observe_close_requests(&self) -> Result<BrowserCloseObserver>;
}

impl BrowserEnvironment {
    /// Página composta, oculta e sem navegação, apta a ser destino de `put_NewWindow`.
    pub async fn attach_composed_unnavigated(
        &self, parent: Rc<dyn platform::Window>, bounds: RectF,
    ) -> Result<BrowserPage>;
}
```

`finish_attach` passa a receber `url: Option<&str>`; as duas linhas de `Settings` continuam antes
de qualquer `accept`. `accept` faz `SetNewWindow(&target.webview)`, `SetHandled(true)`,
`deferral.Complete()`; `Drop` faz `reject`, para nunca deixar scripts do opener bloqueados.

Runtime (`browser_host.rs`):

```rust
impl NativeBrowserRuntime {
    /// Cria o controller sem navegar, entrega-o ao pedido e só então lê a identidade CDP.
    pub fn prepare_popup_page(
        &mut self, model: &mut BrowserModel, tab: BrowserTabId,
        parent: Rc<dyn platform::Window>, bounds: RectF, request: BrowserPopupRequest,
    ) -> Result<(RuntimeAttachment, LocalBoxFuture<'static, NativePageOutcome>), String>;
}
```

A ordem dentro do future é `attach_composed_unnavigated` → `request.accept(&page)` →
`devtools_target_id()` → `complete_page`/`bind_runtime`. O target é lido **depois** do `accept`
porque o conteúdo web é substituído (fato da referência; a troca de ID em si é hipótese, como
`popup-contract.md` já registra).

Coordenador (`app/src/browser/popups.rs`):

```rust
impl BrowserCoordinator {
    pub(super) fn open_popup_tab(
        &mut self, opener: RuntimeBinding, request: BrowserPopupRequest,
        ctx: &mut ModelContext<Self>,
    ) -> Result<PendingTabCreation, String>;
}
```

1. Resolver o `SessionOwner` do **opener** por `model.tab_context(opener.tab_id())` — mesmo
   grupo/sessão, nunca o grupo selecionado na view naquele instante.
2. Política: `!user_initiated` → `reject`. Esquema fora de `http`/`https`/`about:blank` → `reject`.
   Opener retirado ou projeto não vivo → `reject`.
3. `open_project_tab(owner, uri, ctx)`; no commit, `prepare_popup_page` em vez de `prepare_page`.
4. Se `ensure_metadata_available` falhar (outra operação pendente), enfileirar **um** pedido por
   opener com prazo curto e rejeitar os demais; o deferral mantém o script bloqueado nesse
   intervalo.
5. `WindowCloseRequested` da aba popup → `close_project_tab(tab, ctx)`.
6. Exclusão de projeto, cancelamento e descarte concluem o pedido (`reject`) — exigência já escrita
   em `popup-contract.md`.

Seleção: `target=_blank`/Ctrl+clique (`name` vazio, sem tamanho) abrem em segundo plano ou
selecionam conforme decisão de produto; popups com tamanho (`requested_size.is_some()`, típico de
OAuth) selecionam a nova aba e, ao fechar, reselecionam o opener.

### Riscos

- Aba de OAuth persistida e restaurada após reinício não tem sentido; o modelo não tem hoje noção
  de aba efêmera. Questão aberta para `project_browser`.
- URL durável de um popup `window.open('')` é `about:blank` e o script navega depois; o fluxo de
  `persist_native_document` precisa aceitar isso sem tratar como navegação humana.
- Um clique feito pelo agente via CDP provavelmente chega com `IsUserInitiated = TRUE`
  (**[HIPÓTESE]**), e `open_project_tab` é a entrada "confiável da GUI". Decidir se popups de aba
  sob lease de agente passam por outra entrada.
- Tempestade de popups: sem bloqueador nativo, o limite por opener do passo 4 é a única barreira.
- A identidade CDP da página destino pode mudar no `accept`; ler antes dá binding errado.
- Login Google/Facebook não fica aprovado por isto (mesma ressalva de `popup-contract.md`).

### Como testar no probe

- Fixtures no servidor HTTP local de `composition.mjs`: `opener.html` com (1) link
  `target=_blank`, (2) botão `window.open('/popup.html','oauth','width=500,height=600')`,
  (3) `setTimeout(() => window.open(...))` sem gesto; `popup.html` executa
  `window.opener.postMessage(...)`, espera resposta e chama `window.close()`.
- `probe.rs`: flag `--popups` que consome `observe_popups`, cria a página com
  `attach_composed_unnavigated` e imprime `Browser probe popup: <uri> user=<bool>`.
- Asserções via CDP: `window.opener !== null` no popup; mensagem de ida e volta recebida; número de
  targets `page` igual ao número de páginas do probe; `devtools_target_id()` lido após `accept`
  coincide com um target listado; cookie da sessão sintética visível no popup (perfil
  compartilhado); caso (3) rejeitado sem novo target; após `window.close()`, target removido.
- `capture-host.ps1`: enumerar janelas de topo dos PIDs do host e do navegador e exigir que só
  exista a janela do probe (prova de que nenhum popup nativo escapou).
- Ctrl+clique físico exige modificador em `click-host.ps1` (hoje `-Action` aceita só
  `Click|Move|Wheel|HorizontalWheel`).

---

## 3. Botão direito e menu de contexto

### Verificado em fonte

- **[FATO-DOC]** `SendMouseInput` aceita os tipos de botão direito, do meio e X; para X,
  `mouseData` indica o botão (1 ou 2). O ponto é em coordenadas de cliente do WebView. O exemplo
  oficial repassa **todas** as mensagens de mouse (`static_cast` do `WM_*`), captura o mouse em
  `WM_LBUTTONDOWN`/`WM_MBUTTONDOWN`/`WM_RBUTTONDOWN`/`WM_XBUTTONDOWN` e libera nos respectivos
  `*UP`; recomenda `SetCapture`/`ReleaseCapture` para arrastes que saem da janela.
  [ICoreWebView2CompositionController::SendMouseInput](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2compositioncontroller#sendmouseinput)
- **[FATO-DOC]** `ContextMenuRequested` dispara quando o usuário pede o menu e o conteúdo não o
  desabilitou; se o host não tratar, **o WebView exibe o menu padrão**. `Location` é relativa ao
  canto superior esquerdo do WebView. `AreDefaultContextMenusEnabled` é `TRUE` por padrão.
  [ICoreWebView2_11](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2_11),
  [ContextMenuRequestedEventArgs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2contextmenurequestedeventargs),
  [ICoreWebView2Settings](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2settings)
- **[FATO-DOC]** `NotifyParentWindowPositionChanged` informa que o HWND pai (ou ancestral) se
  moveu e "é necessário para acessibilidade e certos diálogos do WebView funcionarem corretamente".
  [ICoreWebView2Controller](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller#notifyparentwindowpositionchanged)
- **Não encontrado na documentação:** nenhuma afirmação explícita sobre o posicionamento do menu
  padrão em hospedagem visual, nem sobre em qual evento (down ou up) o menu é pedido.

### O que o código faz hoje

- **[FATO-CÓDIGO]** O enum `Event` tem `RightMouseDown { position, cmd, shift, click_count }`
  (`crates/warpui_core/src/event.rs:130-135`) e **não tem** `RightMouseUp`, `RightMouseDragged` nem
  `MiddleMouseUp`. `RightMouseDown` também não carrega `ctrl`/`alt`.
- **[FATO-CÓDIGO]** O laço do winit descarta a soltura de qualquer botão que não seja o esquerdo:
  `ElementState::Released` → `MouseButton::Left => LeftMouseUp`, `_ => None`
  (`event_loop/mod.rs:1236-1247`).
- **[FATO-CÓDIGO]** `BrowserInputSurface` só trata `MouseMoved`, `LeftMouseDown`,
  `LeftMouseDragged`, `LeftMouseUp` e `ScrollWheel` (`browser_input.rs:162-291`). Um clique direito
  sobre a página cai no `_ => {}` e segue para os ancestrais; a página não recebe nada.
- **[FATO-CÓDIGO]** Os bounds do controller são mantidos relativos à janela, além do offset/clip da
  visual (`browser.rs:369-388`), seguindo o exemplo oficial citado em `input-gate.md`. Nenhum
  caminho chama `NotifyParentWindowPositionChanged` quando a janela se move.
- **[FATO-CÓDIGO]** Não há `SetCapture`; a captura de arrasto depende de o winit continuar
  entregando `LeftMouseDragged` fora da janela.

### Desenho proposto

1. Acrescentar ao enum compartilhado:

   ```rust
   RightMouseUp {
       position: Vector2F,
       modifiers: ModifiersState,
   },
   ```

   e emiti-lo em `event_loop/mod.rs` no ramo `Released`. O enum é casado exaustivamente em vários
   pontos (`event.rs:22-39`, `217-224`, `262-270`, `290-410`) e `RightMouseDown` aparece em 27
   arquivos do workspace; a inclusão é mecânica, mas ampla. Em outras plataformas o evento apenas
   nunca é emitido.
2. Em `BrowserInputSurface`, sob o mesmo `with_button_input`:
   - `RightMouseDown` com `hit` → `focus()`, `MOVE`, `RIGHT_BUTTON_DOWN` com
     `VIRTUAL_KEYS_RIGHT_BUTTON` (+ `SHIFT`); marcar `right_down: Cell<bool>` na página; devolver
     `true` para o menu da pane do WarpUI não abrir por cima.
   - `RightMouseUp` com `right_down` → `RIGHT_BUTTON_UP`; devolver `true`.
   - `RightMouseDown` fora da página → mesma devolução de foco do clique esquerdo
     (`browser_input.rs:234-236`).
   - Generalizar `button_down: Cell<bool>` (`browser.rs:273-274`) para um conjunto de botões, para
     que `set_visible(false)`/`close` limpem todos.
3. Menu padrão do WebView2 na v1; sem `ContextMenuRequested`. Um menu próprio em WarpUI
   (`Handled` + deferral + `SelectedCommandId`) fica para depois.
4. Chamar `controller.NotifyParentWindowPositionChanged()` quando a janela se move
   (`ConvertedEvent::WindowMoved`, `event_loop/mod.rs:1110-1124`), por página visível:

   ```rust
   impl BrowserPage {
       pub fn notify_parent_moved(&self) -> Result<()>;
   }
   ```

Botão do meio e botões X (voltar/avançar do mouse) seguem o mesmo molde e ficam fora do mínimo; o
WarpUI já tem `BackMouseDown`/`ForwardMouseDown`, que podem ir direto para `go_back`/`go_forward`
pelo coordenador.

### Riscos

- **[HIPÓTESE]** O Chromium no Windows pede o menu de contexto na **soltura** do botão; se for
  assim, sem `RightMouseUp` o menu nunca aparece, e enviar down+up juntos no `RightMouseDown`
  funcionaria como paliativo com semântica errada (menu ao pressionar, sem gesto de arrasto
  direito). Não usar o paliativo no produto; serve só para isolar o problema no probe.
- **[HIPÓTESE]** O menu padrão abre em janela popup própria, acima da camada DirectComposition do
  WarpUI, e é posicionado a partir dos bounds do controller. Como os bounds já são relativos à
  janela, a posição deve bater; depois de mover a janela, pode não bater sem o passo 4. Nada disso
  está escrito na referência — precisa de captura.
- Escala: o ponto enviado já é multiplicado por `backing_scale_factor` (`browser.rs:446-450`);
  conferir a posição do menu em DPI ≠ 100%.
- O menu padrão contém "Inspecionar", "Salvar como", "Imprimir" etc., que abrem UI do navegador
  fora do controle do host. Aceitável no probe; no produto, filtrar exige `ContextMenuRequested`.
- Foco: enquanto o menu popup está aberto, o foco Win32 sai da página; verificar se os estados
  `keyboard_focus` continuam coerentes ao fechar com Esc.

### Como testar no probe

- `click-host.ps1`: acrescentar `-Action RightClick` (e `RightDown`/`RightUp` separados para o
  caso da hipótese acima).
- Fixture com listeners de `mousedown`, `mouseup` e `contextmenu` gravando `button` e
  `clientX/clientY`. Asserções: `contextmenu` recebido uma vez em cada página, com coordenadas
  iguais ao ponto clicado menos a origem da página (64 px de cabeçalho no probe); clique direito
  no overlay e no cabeçalho **não** gera `contextmenu` no DOM.
- `capture-host.ps1` após o clique direito: a captura deve mostrar o menu com o canto no ponto do
  clique (tolerância de poucos pixels); repetir depois de mover a janela do probe e com a página
  da direita (offset X ≠ 0).
- Fechar com Esc via `type-host.ps1` e confirmar que digitar em seguida ainda chega ao input.

---

## 4. Cursor da página

### Verificado em fonte

- **[FATO-DOC]** `CursorChanged` dispara quando o WebView acha que o cursor deve mudar. O app deve
  enviar `LEAVE` (além de `MOVE`) por `SendMouseInput` para garantir que o mouse está de fato
  dentro do WebView que emite `CursorChanged`.
- **[FATO-DOC]** `get_Cursor` devolve um `HCURSOR`, a ser aplicado em `WM_SETCURSOR` com
  `::SetCursor` ou no HWND pai com `::SetClassLongPtr`; o handle pode ser liberado, então
  recomenda-se `CopyCursor`/`DestroyCursor` para guardá-lo.
- **[FATO-DOC]** `get_SystemCursorId` devolve o ID de cursor de sistema (ex.: `IDC_IBEAM`) e
  **0 quando a página usa cursor CSS personalizado**; usar com `LoadCursor(nullptr,
  MAKEINTRESOURCE(id))`.
  Tudo em
  [ICoreWebView2CompositionController](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2compositioncontroller#add_cursorchanged)

### O que o código faz hoje

- **[FATO-CÓDIGO]** **Não aplica o cursor da página.** Não há `add_CursorChanged`, `Cursor` nem
  `SystemCursorId` em `browser.rs`, `browser_input.rs`, `browser_events.rs`, `browser_host.rs`,
  `windows/browser_composition.rs` ou no probe. `input-gate.md` já lista "cursor" como pendente.
- **[FATO-CÓDIGO]** `MOVE` e `LEAVE` já são enviados, com dono único de ponteiro por ambiente
  (`browser.rs:429-445`, `browser_input.rs:163-185`) — a pré-condição da referência está atendida.
- **[FATO-CÓDIGO]** O cursor do WarpUI passa por `platform::Cursor` (10 variantes,
  `warpui_core/src/platform/mod.rs:667-679`) → `CustomEvent::SetCursorShape`
  (`delegate.rs:543-550`) → `Window::set_cursor_icon` (`window.rs:1310-1327`), que chama
  `winit::Window::set_cursor`. O tratamento do evento aplica o cursor na **janela ativa**
  (`event_loop/mod.rs:740-752`); `reset_cursor` volta para `Arrow` (`core/app.rs:2346-2349`).

### Desenho proposto

Aplicar direto na janela winit do pai, sem passar por `platform::Cursor` (que não tem espera,
ajuda, redimensionamento diagonal etc.) nem por `active_window()`.

```rust
// browser_cursor.rs
/// `None` para ID 0 (cursor CSS personalizado) ou ID desconhecido.
fn cursor_icon(system_cursor_id: u32) -> Option<winit::window::CursorIcon>;

impl Window {
    #[cfg(all(windows, feature = "project-browser"))]
    pub(super) fn set_browser_cursor(&self, icon: CursorIcon);
}

impl BrowserPage {
    /// Reaplica o último cursor informado pela página, se ela for a dona do ponteiro.
    fn apply_cursor(&self);
}
```

- Registrar `add_CursorChanged` em `attach_composed_inner` (`browser.rs:168-221`); guardar o token
  em `CompositionPage` e removê-lo no `Drop`. O handler lê `SystemCursorId`, grava
  `cursor: Cell<CursorIcon>` na página e aplica **somente se** a página for a dona atual do
  ponteiro (`PointerOwner`, `browser_input.rs:25-51`).
- Reaplicar em cada `MOVE` encaminhado, porque qualquer `reset_cursor` do WarpUI entre dois
  movimentos devolve a seta.
- Em `LEAVE`, não fazer nada: o elemento do WarpUI sob o ponteiro define o seu; se nenhum definir,
  chamar `set_browser_cursor(CursorIcon::Default)` uma vez.
- Tabela mínima de `cursor_icon` (IDs de `winuser.h`; conferir contra
  [LoadCursorW](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-loadcursorw)
  ao implementar): `IDC_ARROW`→`Default`, `IDC_IBEAM`→`Text`, `IDC_HAND`→`Pointer`,
  `IDC_WAIT`→`Wait`, `IDC_APPSTARTING`→`Progress`, `IDC_CROSS`→`Crosshair`, `IDC_NO`→`NotAllowed`,
  `IDC_HELP`→`Help`, `IDC_SIZEALL`→`Move`, `IDC_SIZEWE`→`EwResize`, `IDC_SIZENS`→`NsResize`,
  `IDC_SIZENWSE`→`NwseResize`, `IDC_SIZENESW`→`NeswResize`.
- ID 0 (cursor CSS personalizado): seta na v1. Suportar exige `get_Cursor` + `CopyCursor` e aplicar
  o `HCURSOR` no `WM_SETCURSOR` do winit, o que o winit não expõe diretamente.

### Riscos

- Disputa com o WarpUI: um `SetCursorShape(Arrow)` enfileirado pode chegar depois do handler e
  sobrescrever o cursor da página até o próximo movimento. A reaplicação no `MOVE` limita o efeito
  a um quadro; medir se pisca.
- **[HIPÓTESE]** Com o foco Win32 na página, `active_window()` pode ser `None` e o WarpUI deixaria
  de aplicar os próprios cursores (ex.: sobre a barra de endereço). É efeito colateral do item 1,
  não deste desenho, mas aparece no mesmo teste.
- Cursores que o Chromium desenha com recursos próprios (zoom, grab, mãos de arrasto) chegam com
  ID 0 e viram seta.
- `CursorChanged` de uma página coberta por overlay: o filtro por dono do ponteiro existe para
  isso; a saída atrasada já é tratada em `PointerOwner::leave`.

### Como testar no probe

- Fixture com `<a href>`, `<input type=text>`, um `div` com `cursor: wait` e outro com
  `cursor: url(...)`.
- Novo helper `script/project-browser/cursor-host.ps1` (`GetCursorInfo` + comparação com
  `LoadCursor(IDC_*)`), devolvendo o nome do cursor de sistema atual ou `custom`.
- `composition.mjs --composed --pointer-only`: após cada `Move` de `click-host.ps1` e a
  confirmação DOM do movimento (já existente), assertar: link → mão; input → I-beam; `wait` →
  espera; overlay magenta e cabeçalho → seta; voltar à página → cursor da página restabelecido;
  segunda página → cursor dela, não o da primeira.
- Unitário sem WebView: `cursor_icon` (incluindo 0 e ID desconhecido).

---

## Ordem de implementação recomendada

1. **Cursor (4)** — menor superfície: um handler, um `Cell`, sem mudar enum compartilhado nem
   modelo. Usa a infraestrutura de `MOVE`/`LEAVE` que já existe e dá sinal visual imediato de que a
   ponte de ponteiro está certa.
2. **Botão direito (3)** — mesma ponte de mouse; o custo é a inclusão de `RightMouseUp` no enum
   `Event`. Deve vir antes dos atalhos porque fecha o conjunto de entrada espacial e revela cedo as
   hipóteses de foco/posicionamento do menu.
3. **Atalhos (1)** — maior impacto de uso (hoje o teclado fica preso na página), mas depende de
   decidir o encanamento do `EventLoopProxy` e de medir as hipóteses de foco de janela.
4. **Popups (2)** — o mais caro: criação sem navegação, deferral, nova entrada no coordenador,
   reconfirmação de identidade CDP e decisão de modelo sobre abas efêmeras. É pré-requisito do gate
   de OAuth, não do uso básico da pane.

Hipóteses a derrubar primeiro, todas baratas no probe: (a) `Focused(false)` no host quando a página
ganha foco; (b) handler de aceleradoras assíncrono em composição; (c) menu de contexto pedido na
soltura e posicionado pelos bounds do controller; (d) popup nativo escapando hoje sem handler.
