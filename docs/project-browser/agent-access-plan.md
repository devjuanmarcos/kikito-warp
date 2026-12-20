# Acesso de agentes ao navegador embutido — plano

Data: 01/12/2026. Escopo: investigação somente leitura. Nenhum `.rs` foi alterado e nenhum
`cargo` foi executado. Tudo em "Verificado" foi lido no checkout e tem arquivo:linha; tudo em
"Proposta" ainda não existe. Onde algo depende de comportamento externo (WebView2, Claude Code,
Codex) e não foi exercitado aqui, está marcado como **hipótese**.

Objetivo: Codex e Claude Code, rodando em terminais do Kikito, descobrem sozinhos o projeto do
seu terminal, abrem/usam abas do seu próprio grupo e operam a página sem disputar abas com
outros agentes — substituindo o `opera-play` (Opera na porta 9223).

## Resumo executivo

1. **O control plane não funciona no Windows hoje, e o navegador só existe no Windows.** Esse é
   o bloqueio número um e precede qualquer ação `browser.*` (seção 1.3).
2. O despacho de ações é **síncrono**; abrir aba (espera SQLite) e chamar CDP (callback nativo)
   são assíncronos. É preciso um caminho de resposta adiada no bridge (seção 1.4).
3. A cadeia UUID do terminal → pane → aba do workspace → projeto **já tem todas as peças**,
   mas nenhuma função as liga, e um acessor é privado (seção 2).
4. Recomendação para o primeiro marco: **ferramentas de alto nível implementadas pelo próprio
   app via `CallDevToolsProtocolMethod`**, expostas por ações do control plane e por um servidor
   MCP stdio. Sem porta de depuração, sem CDP cru. Isso **não entrega Playwright**; Playwright
   por CDP fica para o segundo marco, atrás do gateway com filtro por lease (seção 3b).

---

## 1. Mapa do que existe (verificado)

### 1.1 Exemplo ponta a ponta: `warpctrl tab create`

| Etapa | Onde | O que acontece |
| --- | --- | --- |
| Entrada do executável | `app/src/lib.rs:763-766` | `ControlArgs::from_control_mode_env()` detecta o modo `--warpctrl` antes do parser normal; no Windows chama `attach_to_parent_console()` e sai por `run_and_exit`. `warpctrl` é um modo do executável principal, não um binário separado. |
| Declaração CLI | `crates/warp_cli/src/local_control/mod.rs:276-285` (`TabCommand::Create(TabCreateArgs)`), `:610-617` (args), `:563-607` (`TargetArgs`: `--instance`, `--pid`, `--window`, `--tab`, `--pane`, `--session`) | clap. |
| Montagem do pedido | `crates/warp_cli/src/local_control/commands.rs:366-373` → `run_action_with_params` em `:769-796` | Lista instâncias (`discovery::list_instances`), seleciona (`select_instance`), cria `RequestEnvelope::new(Action::with_params(...))`, preenche `request.target`, chama `client::send_request`, imprime JSON/NDJSON/texto. |
| Declaração no catálogo | `crates/local_control/src/catalog.rs:220` (`TabCreate => { name: "tab.create", status: Implemented, target: Tab, params: TabCreate, result: Acknowledgement }`) | O macro `define_action_catalog!` (`:124-189`) gera `ActionKind`, `ALL`, `metadata()` e `is_implemented()`. `ActionParameterSpec` (`:60-80`) e `ActionResultSpec` (`:85-102`) são enums fechados. |
| Tipos de parâmetro | `crates/local_control/src/protocol.rs:167-173` (`TabCreateParams`, `deny_unknown_fields`) | Envelope em `:313-331`, resposta em `:374-405`, erros em `:457-477`. |
| Descoberta | `crates/local_control/src/discovery.rs:104-116` (`InstanceRecord`: endpoint + referência do broker, **nunca token**), `:280-289` (`discovery_dir`), `:295` (`list_instances` faz `app.ping` autenticado) | Registro por instância em diretório privado. |
| Credencial | cliente `crates/local_control/src/client.rs:179-197` → broker `app/src/local_control/mod.rs:346-403`; emissão em `:451-500` | Socket Unix 0600 + UID do par informado pelo kernel (`:410-431`). Concede **uma ação exata**, TTL de 5 min (`:480-484`), no máximo 128 ativas (`:100`), guardada só em memória. `CredentialGrant::verify_for_action` em `crates/local_control/src/auth.rs:124-152`. A credencial não é consumida no uso (`lookup_credential`, `mod.rs:619-641`): pode ser reutilizada para a mesma ação até expirar. |
| HTTP | `app/src/local_control/mod.rs:252-254` (`POST /v1/control` em `127.0.0.1:<porta efêmera>`, bind em `:212-216`), handler em `:508-597` | Ordem: `validate_loopback_headers` (`:652-678`: rejeita qualquer `Origin`, exige `Host` exato) → feature flag → `Authorization: Bearer` → grant → decodifica envelope → `bridge_spawner.spawn(...)` para a thread da GUI (`:578-581`). |
| Thread da GUI | `app/src/local_control/bridge.rs:40-194` | Revalida flag, versão, autoridade (`validate_request_authority`, `:197-213`), **Settings > Scripting** (`ensure_action_allowed` → `permissions.rs:41-60`), alvo (`resolver.rs:57-87`) e despacha num `match` exaustivo sobre `ActionKind` (`:70-189`). `TabCreate` cai em `handlers::app_state::handle` (`app_state.rs:48-60`). |
| Resposta | `bridge.rs:190-193` → `mod.rs:592-596` | `ResponseEnvelope::ok/error`; HTTP 200 ou 400. |
| Revogação | `app/src/local_control/mod.rs:141-148`, `:153-177` | O servidor assina `LocalControlSettings`; desligar Scripting chama `stop`, que derruba runtime, listener, registro e, com eles, o mapa de credenciais. |

Portão de configuração: `app/src/settings/local_control.rs:33-37` (`LocalControlMode`), padrão
ligado só em canais dogfood (`:41-47`), valor em armazenamento seguro, nunca sincronizado
(`:123-129`). Flag: `FeatureFlag::WarpControlCli`, ligada pela feature Cargo `warp_control_cli`
(`app/Cargo.toml:1013`, `app/src/features.rs:502-503`) e listada em `DOGFOOD_FLAGS`
(`crates/warp_features/src/lib.rs:1073`).

### 1.2 Navegador: o que o coordenador já oferece

- `BrowserCoordinator` é singleton (`app/src/browser.rs:45-55`, `:123`), só compilado com
  `windows` + `local_fs` + `project-browser` (`app/src/lib.rs:1694`; nota em `progress.md:504-505`).
- `open_project_tab(owner: SessionOwner, url, ctx)` em `app/src/browser/operations.rs:51-65`.
  O comentário diz "Trusted GUI entry point. Agent callers must first resolve terminal
  ownership". Valida projeto vivo, prepara a aba, grava no SQLite e só então publica
  (`:162-195`, `:197-289`). Devolve `PendingTabCreation` (`app/src/browser.rs:25-42`), uma
  future — **não** um resultado imediato. Só uma operação de metadados por vez
  (`ensure_metadata_available`, `operations.rs:112-121`).
- `SessionOwner { project_id, terminal_session_id: Option<Uuid> }` em
  `crates/project_browser/src/lib.rs:43-48`; `ensure_session` rejeita UUID nulo (`:152-174`).
  `visible_tabs(session)` lista só abas próprias ou explicitamente compartilhadas (`:246-255`).
- Lease de escrita: `acquire` (`lib.rs:265-292`), `authorize` (`:294-305`), `release`,
  `disconnect(session)` (`:317-326`). Runtime: `resolve_runtime(lease)`, `begin_runtime_command`,
  `finish_runtime_command` em `crates/project_browser/src/runtime.rs:144-197`.
- **Todas as operações do coordenador hoje são humanas.** `navigate_project_tab` e
  `close_project_tab` chamam `take_control`, que revoga o lease do agente
  (`operations.rs:131-141`); `control_project_navigation_as_user` idem
  (`app/src/browser/controls.rs:8-35`). Não existe nenhum caminho "como agente" no coordenador.
- A página nativa só nasce quando uma `BrowserView` pede:
  `request_native_page(tab, window, bounds, ctx)` em `app/src/browser/native.rs:81-134`, chamada
  por `BrowserView::ensure_native_page` (`app/src/browser/view.rs:264-275`). Exige `WindowId` e
  bounds. O host cria o controller oculto (`attach_composed_hidden`,
  `crates/warpui/src/windowing/winit/browser_host.rs:113-116`).
- Perfil global em `secure_state_dir()/browser/profile` (`native.rs:106-112`), runtime criado
  com `NativeBrowserRuntime::new`, isto é, **sem** porta de depuração (`browser_host.rs:44-46`).

### 1.3 Host WebView2

- `BrowserEnvironment::create(profile_dir, debug_port: Option<NonZeroU16>)` em
  `crates/warpui/src/windowing/winit/browser.rs:81-119`. Com porta, passa
  `--remote-debugging-port=<p> --remote-debugging-address=127.0.0.1` (`:89-93`). O argumento é do
  **ambiente inteiro** e fixado na criação: ligar ou desligar exige recriar o runtime.
- Único uso de CDP: `devtools_target_id` (`browser.rs:529-551`), que chama
  `CallDevToolsProtocolMethod("Target.getTargetInfo", "{}")`. **Não existe `cdp_call` genérico**
  nem receptor de eventos CDP (confirmado também em `devtools-spike.md:58`).
- `finish_attach` desliga `AreHostObjectsAllowed` e `IsWebMessageEnabled` (`browser.rs:253-258`):
  não há ponte privilegiada da página para o host.

### 1.4 Lacunas estruturais encontradas (verificado)

**A. Control plane desligado no Windows.**
`local_control_publication_supported()` devolve `cfg!(not(target_os = "windows"))`
(`app/src/local_control/mod.rs:642-644`); `refresh_for_settings` para o servidor nesse caso
(`:158-161`). O broker inteiro é `#[cfg(unix)]` (`:239-245`, `:260-261`, `:313-444`). No cliente,
`request_credential_over_owner_ipc` fora de Unix devolve `LocalControlDisabled`
(`crates/local_control/src/client.rs:166-176`). `set_private_dir_permissions` e
`set_private_permissions` fora de Unix também falham fechado
(`crates/local_control/src/discovery.rs:471-495`), e `discovery_dir` só conhece
`XDG_RUNTIME_DIR`/`HOME` (`:280-289`). O instalador do wrapper aponta para `/usr/local/bin`
(`app/src/workspace/cli_install.rs:16-17`). Consequência: `warpctrl` nunca encontra instância no
Windows, e o navegador é Windows-only. Sem resolver isso, nada do resto é alcançável.

**B. Despacho síncrono.** `LocalControlBridge::handle_request` devolve `ResponseEnvelope`
diretamente (`bridge.rs:40-45`) e o handler HTTP só aguarda o `spawn` (`mod.rs:578-581`).
`open_project_tab` devolve future; CDP responde por callback na STA. Bloquear a thread da GUI
esperando qualquer um dos dois é deadlock.

**C. Identidade.** O `session_id` que o control plane expõe é o `PaneId` opaco
(`app/src/local_control/handlers/metadata.rs:916`, `:625-641`), não o UUID do terminal. O
`--session` do CLI (`warp_cli/.../mod.rs:604-606`) carrega esse `PaneId`. O exemplo da
especificação (`warpctrl browser ensure --session $env:WARP_TERMINAL_SESSION_UUID`,
`impl/project-browser.md:200`) colide com esse significado.

---

## 2. Resolução de identidade

### 2.1 O que já existe (verificado)

1. **Injeção.** `add_session_focus_env_vars` grava `WARP_TERMINAL_SESSION_UUID` como hex dos
   bytes do UUID (`crates/warp_terminal/src/focus_env.rs:16-26`), chamada em toda criação de
   sessão (`app/src/pane_group/mod.rs:6122`). Os bytes vêm de `Uuid::...as_bytes().to_vec()`
   (`pane_group/mod.rs:1445`, `:2184`), portanto 16 bytes → 32 caracteres hex, conversível para
   `uuid::Uuid` com `Uuid::from_slice`. A variável é repassada ao WSL via `WSLENV`
   (`crates/warp_terminal/src/local_tty/windows/environment.rs:227`).
2. **UUID → pane.** `PaneGroup::find_terminal_pane_by_session_uuid(&[u8]) -> Option<PaneId>`
   (`app/src/pane_group/mod.rs:2273-2277`), que ignora panes ocultas para fechamento. O deep
   link `…://session/<hex>` já percorre todas as janelas com ela
   (`app/src/uri/mod.rs:569-584`: `WorkspaceRegistry::all_workspaces` → `tab_views()` →
   `find_terminal_pane_by_session_uuid`), com `decode_uuid_hex` em `:1752-1764`. O comentário de
   `TerminalPane::session_uuid` diz que o UUID identifica a sessão "across app restarts"
   (`app/src/pane_group/pane/terminal_pane.rs:188-191`); a restauração em si não foi exercitada
   nesta investigação.
3. **Aba do workspace → projeto.** Cada aba tem `workspace_tab_id: String` (UUID próprio,
   `app/src/tab.rs:354`, `:382`). `WorkspaceModel::tab_identity_id(&str) -> Option<TabId>` e
   `tab_owner(TabId) -> Option<ProjectId>` (`app/src/local_workspace/model.rs:756-768`). O
   vínculo é criado por `assign_active_tab_to_local_workspace_project`
   (`app/src/workspace/view.rs:4274-4307`), usando o projeto **selecionado no momento da criação
   da aba**.
4. **Modelo único.** `WorkspaceModel` é criado uma vez (`app/src/lib.rs:1683-1693`) e o
   coordenador já guarda o handle (`app/src/browser/native.rs:30`, `:36-51`).
5. **Projeto → `project_browser::ProjectId`.** `ProjectId::new(u64)`
   (`crates/project_browser/src/lib.rs:25-28`), mesmo padrão de `open_local_browser`
   (`workspace/view.rs:3669`).

### 2.2 O que falta (proposta)

Não há função que componha os cinco passos, e falta um elo: dado o `ViewHandle<PaneGroup>`
encontrado no passo 2, obter o `workspace_tab_id`. `Workspace::tab_views()` expõe só os pane
groups (`workspace/view.rs:8679-8681`) e `Workspace.tabs` é privado.

Implementar:

- `app/src/workspace/view.rs`: acessor
  `pub(crate) fn workspace_tab_id_for_pane_group(&self, id: EntityId) -> Option<&str>`.
- Novo `app/src/browser/identity.rs` (incluído por `#[path]` em `native.rs`, como
  `events.rs`/`controls.rs`/`operations.rs`):

  ```rust
  pub struct TerminalOrigin { pub window: WindowId, pub owner: SessionOwner }

  pub fn resolve_terminal_origin(uuid_hex: &str, ctx: &AppContext)
      -> Result<TerminalOrigin, TerminalOriginError>;
  ```

  Passos: decodificar 32 hex → 16 bytes → `Uuid` (rejeitar nulo); varrer
  `WorkspaceRegistry::all_workspaces`; exigir **exatamente uma** pane (duas ocorrências →
  `Ambiguous`); obter `workspace_tab_id`; `tab_identity_id` → `tab_owner`; confirmar que o
  projeto ainda existe; montar `SessionOwner { project_id, terminal_session_id: Some(uuid) }`.
  Mover `decode_uuid_hex` de `app/src/uri/mod.rs` para um ponto compartilhado em vez de duplicar.
- Erros distintos, mapeados para `ErrorCode` existentes (`protocol.rs:457-477`):
  `InvalidParams` (hex malformado), `MissingTarget` (terminal não encontrado ou fechado),
  `AmbiguousTarget`, e **"terminal sem projeto"** (`tab_owner` = `None`) como
  `TargetStateConflict` com mensagem acionável ("abra este terminal dentro de um projeto").

Regras:

- **Nunca** cair para `selected_project()`, janela ativa ou pane em foco. O resolvedor atual de
  alvos faz exatamente isso (`resolver.rs:137-156`, `:352`, `:399`); as ações `browser.*` não
  podem passar por ele. Para isso `browser.*` deve rejeitar qualquer `TargetSelector`.
- Resolver a cada pedido, não guardar em cache o projeto: se o usuário mover a aba para outro
  projeto, o próximo pedido passa a enxergar outro grupo. A sessão do navegador é chaveada por
  `(project_id, uuid)` (`lib.rs:159`), então as abas antigas ficam no grupo do projeto anterior.
  Esse comportamento precisa de decisão de produto (pergunta 4).
- O UUID é uma **alegação**, não autenticação: qualquer processo do mesmo usuário pode enviar o
  UUID de outro terminal. Isso é coerente com o limite já declarado do broker
  (`app/src/local_control/mod.rs:48-53`) e com `impl/project-browser.md:314-316`: isolamento
  operacional entre agentes cooperativos, não sandbox.
- WSL/SSH: a variável chega ao WSL, mas o transporte local (seção 3, passo 0) não. Primeiro
  marco: erro explícito "sessão remota não suportada"; não navegar `localhost` em silêncio.

Testes: unitários do resolvedor com `App::test` cobrindo duas janelas, dois terminais no mesmo
projeto, terminal sem projeto, UUID inexistente, hex inválido, pane oculta para fechamento, e
projeto selecionado diferente do projeto do terminal (prova de que o foco não interfere).

---

## 3. Menor fatia útil (MVP), em ordem

### Passo 0 — Transporte do control plane no Windows (pré-requisito)

Proposta. Arquivos: `crates/local_control/src/discovery.rs` (diretório em `%LOCALAPPDATA%`,
ACL só do dono no diretório e nos registros, substituindo os dois `#[cfg(not(unix))]` que falham
fechado), `crates/local_control/src/client.rs:166-176` (cliente de named pipe),
`app/src/local_control/mod.rs` (broker em named pipe `\\.\pipe\…-<instance_id>` criado com DACL
restrita ao SID do usuário e `PIPE_REJECT_REMOTE_CLIENTS`; conferir o SID do cliente antes de
ler o pedido, equivalente a `ensure_same_user_peer`; trocar `local_control_publication_supported`).
`validate_local_control_authority` (`discovery.rs:151-167`) amarra o nome do broker ao
`instance_id` e deve continuar valendo para o nome do pipe.

Teste: os de `discovery_tests.rs`/`client_tests.rs` espelhados para Windows; teste manual
`warpctrl app ping` contra o app em execução. Esforço: médio, e é código de segurança — merece
revisão dedicada. Sem isso, todo o resto fica restrito a testes unitários.

### Passo 1 — Despacho assíncrono no bridge

Proposta. `app/src/local_control/bridge.rs`: `handle_request` passa a devolver
`enum Dispatch { Ready(ResponseEnvelope), Pending(oneshot::Receiver<ResponseEnvelope>) }`;
`app/src/local_control/mod.rs:578-591` aguarda o `Pending` no runtime tokio com timeout. Ações
existentes continuam `Ready`. Teste: ação falsa que completa depois, e outra cujo emissor é
descartado (deve virar `BridgeUnavailable`, não travar).

### Passo 2 (a) — `browser.ensure`, `browser.tabs.list`, `browser.tab.open`

Arquivos a tocar:

- `crates/local_control/src/catalog.rs`: grupo `browser { … }`; novo `TargetScope::Browser`;
  novos `ActionParameterSpec::{BrowserSession, BrowserTabOpen}` e
  `ActionResultSpec::{BrowserSession, BrowserTabList, BrowserTab}`.
- `crates/local_control/src/protocol.rs`: structs de parâmetros e resultados com
  `deny_unknown_fields`.
- `app/src/local_control/resolver.rs:31-54` e `:65-79`: os dois `match` exaustivos
  (`Browser` entra no ramo que rejeita seletores).
- `app/src/local_control/bridge.rs:70-189`: novos braços.
- `app/src/local_control/handlers.rs` + novo `handlers/browser.rs` (atrás das mesmas `cfg` do
  coordenador; nas demais plataformas, `UnsupportedAction`).
- `app/src/browser/identity.rs` (seção 2) e novo `app/src/browser/agent.rs` com as entradas
  "como agente" do coordenador.
- `crates/warp_cli/src/local_control/{mod.rs,commands.rs}`: `warpctrl browser ensure|tabs list|tab open`.
  Flag `--terminal-session`, com `env = "WARP_TERMINAL_SESSION_UUID"` no clap — **não**
  reutilizar `--session` (seção 1.4-C).

Contratos (campo `params` do envelope; a resposta vai em `response.data`):

```json
// browser.ensure — entrada
{ "terminal_session": "0f3c…32 hex…" }
// saída
{
  "schema_version": 1,
  "instance_id": "opaque",
  "project_id": 7,
  "project_name": "frontend",
  "terminal_session_id": "0f3c…",
  "browser_session_id": "uuid",
  "profile_scope": "global",
  "tab_scope": "terminal",
  "capabilities": { "tools": true, "cdp": false, "shared_auth": true }
}
```

```json
// browser.tabs.list — entrada
{ "terminal_session": "0f3c…" }
// saída
{ "browser_session_id": "uuid",
  "tabs": [ { "tab_id": "uuid", "url": "http://localhost:3000/", "title": "App",
              "selected": true, "owned": true, "human_control": false, "ready": true } ] }
```

```json
// browser.tab.open — entrada
{ "terminal_session": "0f3c…", "url": "http://localhost:3000" }
// saída
{ "tab_id": "uuid", "browser_session_id": "uuid", "url": "http://localhost:3000/", "ready": true }
```

Diferenças deliberadas em relação ao exemplo da especificação
(`impl/project-browser.md:215-228`): sem `cdp_url` e sem `credential_handle` no primeiro marco,
porque não há endpoint CDP (`capabilities.cdp = false`).

Semântica:

- `browser.ensure` resolve identidade e chama `ensure_session` no modelo. Como grupo vazio não
  precisa sobreviver a restart, pode ser só em memória; se a UI precisar mostrar o grupo vazio,
  persistir pelo mesmo caminho das outras operações. Não abre aba nem pane.
- `browser.tabs.list` usa `visible_tabs(session)` — nunca `sessions_for_project` nem
  `tab_context`, que são consultas confiáveis do host (`lib.rs:180-190`, `:204-220`).
- `browser.tab.open` chama `open_project_tab(owner, url, ctx)`, aguarda o `PendingTabCreation`,
  e depois precisa de **página nativa**: `request_native_page(tab, origin.window, bounds, ctx)`
  com a janela que contém o terminal de origem e bounds padrão (ex.: 1280×800) quando não houver
  `BrowserView` do projeto aberta. Responder `ready: true` só depois do vínculo de runtime
  (`complete_native_page`, `native.rs:136-169`). **Hipótese a validar em probe:** página oculta
  e composta carrega, pinta e responde a `Page.captureScreenshot`; WebView2 pode reduzir
  atividade de controller invisível. Se não funcionar, o primeiro marco abre a pane do navegador
  do projeto (sem roubar foco do teclado) — ver pergunta 3.
- URL: só http/https/`about:blank` (`lib.rs:615-622`; mesma regra em `browser.rs:345-349`).
- Concorrência: `ensure_metadata_available` devolve erro enquanto outra gravação está pendente
  (`operations.rs:112-115`). Com quatro agentes isso vira erro espúrio; o handler deve enfileirar
  e repetir dentro do timeout, em vez de devolver "awaiting persistence" ao agente.

Testes: modelo (já coberto em `creation_tests.rs`/`lib_tests.rs`) + novos em
`app/src/browser/agent_tests.rs` no padrão de `operations_tests.rs`: dois terminais no mesmo
projeto recebem `browser_session_id` distintos e `tabs.list` de um não mostra a aba do outro;
terminal sem projeto → erro; projeto removido durante a gravação → erro e nenhuma aba publicada;
`validate_action_params` rejeita campo desconhecido; qualquer `TargetSelector` é recusado.

### Passo 3 (b) — Como entregar CDP ao agente

| | A. Porta de depuração crua | B. Gateway WebSocket com filtro por lease | C. Ferramentas de alto nível no app |
| --- | --- | --- | --- |
| O que é | `--remote-debugging-port` em 127.0.0.1 (`browser.rs:89-93`); Playwright faz `connectOverCDP` direto | Endpoint próprio que fala CDP com o cliente e traduz/filtra para o motor | O app chama `CallDevToolsProtocolMethod` no controller da aba e expõe `navigate`, `snapshot`, `click`, `screenshot` |
| Isolamento entre agentes | **Nenhum.** O endpoint é do browser inteiro: todos os targets de todos os projetos e grupos | O que a especificação exige (`impl/project-browser.md:252-256`, `:309-312`) | Por construção: cada chamada vai ao controller de uma aba, depois de `authorize_runtime` |
| Exposição do perfil | Qualquer processo local lê cookies e sessões de todos os sites logados, sem credencial | Autenticado e escopado; ainda é superfície de rede nova | Nenhuma porta nova; só o control plane já autenticado |
| Leases / takeover / drenagem | Ignorados (`runtime-bindings.md:59-60`) | Precisa integrar | Usa `begin/finish_runtime_command` diretamente |
| Playwright real | Sim, hoje (provado nos smokes, `progress.md:40-42`) | Sim, depois de uma matriz de compatibilidade | **Não** |
| Liga/desliga | Só recriando o runtime (argumento do ambiente) | Em tempo de execução | Em tempo de execução |
| Esforço | Horas | Semanas: servidor HTTP+WS, reescrita de `Target.*`, sessões, auto-attach, iframes, popups, eventos, lista de métodos permitidos | Dias: `cdp_call` + 5 ou 6 ferramentas |

Detalhes que pesam na escolha:

- B tem duas formas, nenhuma barata. (i) Proxy na frente da porta crua: a porta crua continua
  aberta em loopback para qualquer processo, então o filtro é contornável — só serve se o motor
  aceitar um transporte não-TCP, o que **não foi verificado** para WebView2. (ii) Sintetizar um
  endpoint de browser sobre chamadas por controller, o que exige receptor de eventos CDP e
  chamadas com `sessionId` (**hipótese**: a API WebView2 tem variante "ForSession"; não
  verificado neste checkout) e reimplementar o domínio `Target` que o Playwright usa no attach.
- C não é automaticamente seguro: mesmo numa sessão de página, métodos como `Target.*`,
  `Browser.*`, `Storage.clearCookies` e `Network.getAllCookies` têm alcance além da aba. Por isso
  o que se expõe são **ferramentas com métodos fixos**, nunca um `cdp_call` repassado ao agente
  (mesmo alerta em `devtools-spike.md:131`).

**Recomendação para o primeiro marco: C.** É a única opção que respeita ownership e leases já
modelados sem abrir superfície nova sobre um perfil autenticado, e cabe em dias. O custo é
honesto: o agente não roda Playwright; ele usa ferramentas equivalentes às do `opera-play`
(`tab-new`, `tab-list`, `goto`, `snapshot`, `click`, `type`, `screenshot`). B fica como segundo
marco, e é ele que devolve "Playwright por CDP" com `kikito-browser exec`. A fica restrita aos
probes, como já está documentado em `browser.rs:79-80` e `browser_host.rs:48`.

Implementação de C (proposta):

- `crates/warpui/src/windowing/winit/browser.rs`: `pub async fn cdp_call(&self, method, params)
  -> Result<serde_json::Value>` ao lado de `devtools_target_id` (`:529`), que passa a usá-lo.
  Privado ao host: `pub` no crate `warpui`, mas chamado só por `app/src/browser/agent.rs`.
- `app/src/browser/agent.rs`: para cada comando — resolver origem → sessão → `acquire` (ou
  reutilizar o lease guardado por `browser_session_id`) → `resolve_runtime` →
  `begin_runtime_command` → chamada nativa **sem ceder entre validação e emissão**
  (`command-drain.md:3-6`) → `finish_runtime_command` em sucesso **e** erro, via
  `finish_native_command` (`native.rs:231-247`). A tarefa nativa não pode ser cancelada quando o
  cliente HTTP desconecta (`command-drain.md:63-66`).
- Ações novas no catálogo, todas com `terminal_session` + `tab_id`:

  | Ação | Métodos CDP fixos | Saída |
  | --- | --- | --- |
  | `browser.tab.navigate` `{url}` | `Page.navigate` (validar esquema antes) | `{url, title}` após carregar ou timeout |
  | `browser.tab.snapshot` | `Accessibility.getFullAXTree` | texto compacto com `ref` por nó |
  | `browser.tab.click` `{ref}` | `DOM.scrollIntoViewIfNeeded`, `DOM.getBoxModel`, `Input.dispatchMouseEvent` | ack |
  | `browser.tab.type` `{ref, text, submit?}` | `DOM.focus`, `Input.insertText`, `Input.dispatchKeyEvent` | ack |
  | `browser.tab.screenshot` | `Page.captureScreenshot` | caminho de arquivo PNG em diretório do usuário, não base64 no JSON |
  | `browser.tab.close` | fecha o controller pelo host | ack |

  Segunda onda, não no primeiro marco: console, rede, `evaluate`. `evaluate` executa JS
  arbitrário numa página autenticada; merece configuração própria.
- Erros do modelo viram códigos estáveis: `HumanControl` e `Busy` (`lib.rs:103-106`) →
  `TargetStateConflict` com texto "o usuário assumiu o controle desta aba"; `StaleLease` /
  `StaleRuntime` → `StaleTarget`; `AccessDenied` → `InsufficientPermissions`.
- **Hipótese a validar em probe antes de fechar o desenho:** `Input.dispatchMouseEvent` chega à
  página com controller composto e oculto. O gate de entrada física continua aberto
  (`progress.md:333-337`); entrada sintética por CDP é outro caminho, mas não foi medida.

Testes: unitários de conversão (árvore AX → texto, parse do PNG) no estilo de `parse_target_id`;
testes de coordenador com takeover no meio de um comando e com lease de outra sessão; smoke
Node em `script/project-browser/` com dois "agentes" (dois UUIDs) no mesmo projeto, verificando
que A não lista, não navega e não fecha a aba de B.

### Passo 4 (c) — `kikito-browser mcp` e `kikito-play`

**Onde mora o código (proposta).** Lógica em `crates/warp_cli/src/project_browser/` (parser
clap + cliente, reutilizando `local_control::client` e `selection`), e um **binário de console
pequeno e dedicado** `kikito-browser` (crate novo, ex.: `crates/kikito_browser_cli`, dependendo
só de `local_control` e `rmcp`, que já é dependência do workspace: `Cargo.toml:424`). Motivo
para não ser mais um modo do executável principal como `--warpctrl`: um servidor MCP stdio
precisa de stdout limpo e de partida rápida, e o executável principal é de subsistema GUI que
faz `AttachConsole` (`crates/warp_util/src/windows.rs:7-10`). Se isso interfere com stdio em
pipe é **hipótese não testada**; o binário separado evita a dúvida. `warpctrl browser …`
continua existindo no modo embutido para diagnóstico.

- `kikito-browser mcp`: stdio, **um processo por agente**. Lê `WARP_TERMINAL_SESSION_UUID` do
  próprio ambiente na partida; sem a variável, encerra com erro claro (não escolhe terminal).
  Chama `browser.ensure` na inicialização e traduz cada ferramenta numa ação do control plane.
  Não guarda token em disco; pede credencial por ação ao broker e mantém em memória pelo TTL.
- Ferramentas MCP do primeiro marco: `browser_context` (projeto, grupo, abas), `browser_tab_new`,
  `browser_tab_list`, `browser_navigate`, `browser_snapshot`, `browser_click`, `browser_type`,
  `browser_screenshot`, `browser_tab_close`. Toda ferramenta que age numa página exige `tab_id`
  explícito: não existe "aba ativa" implícita (`impl/project-browser.md:120-121`).
- `kikito-play`: shim (`kikito-play.cmd`/`.ps1`) que chama `kikito-browser play <subcomando>` com
  o vocabulário do `opera-play` (`tab-new`, `tab-list`, `tab-select`, `goto`, `snapshot`,
  `screenshot`). `tab-select` grava a aba corrente em estado **por UUID de terminal** (arquivo em
  diretório do usuário), nunca global. Subcomandos sem equivalente devolvem erro "não suportado
  neste marco" em vez de repassar argumentos.
- `kikito-browser exec -- <cmd>` (credencial temporária injetada no processo filho) só faz
  sentido com o gateway B; fica fora do primeiro marco.

**Configuração do Claude Code** (`.mcp.json` na raiz do projeto, ou `claude mcp add`):

```json
{
  "mcpServers": {
    "kikito-browser": { "command": "kikito-browser", "args": ["mcp"] }
  }
}
```

**Configuração do Codex** (`~/.codex/config.toml`):

```toml
[mcp_servers.kikito-browser]
command = "kikito-browser"
args = ["mcp"]
env_vars = ["WARP_TERMINAL_SESSION_UUID"]
```

Nenhum dos dois blocos contém segredo, porta ou identificador de terminal: o UUID é herdado do
ambiente. **Hipóteses a confirmar nas versões instaladas:** (1) o Claude Code repassa o ambiente
do terminal ao servidor stdio; (2) o Codex filtra o ambiente dos servidores MCP e precisa da
lista explícita (o nome exato da chave, aqui `env_vars`, deve ser conferido). Se a variável não
chegar, o servidor falha na partida com a mensagem certa — é o teste de aceitação dessa etapa.

**Skill curta** (`.claude/skills/kikito-browser/SKILL.md`; para o Codex, o mesmo texto em
`AGENTS.md` ou skill equivalente):

```markdown
---
name: kikito-browser
description: Use para abrir, inspecionar ou testar páginas no navegador embutido do Kikito
  (localhost, apps do projeto, sites já logados). Substitui opera-play.
---
Você está num terminal do Kikito; o navegador já sabe qual é o seu projeto e o seu grupo de abas.
1. Com MCP: use as ferramentas `browser_*` do servidor `kikito-browser`. Sem MCP: `kikito-play`.
2. Comece por `browser_context`. Crie sua aba com `browser_tab_new <url>` e guarde o `tab_id`.
3. Passe sempre o `tab_id`. Leia a página com `browser_snapshot` antes de clicar; use os `ref`.
4. Só existem as suas abas. Não tente portas de depuração, CDP direto nem o Opera.
5. Erro "usuário assumiu o controle": pare e avise; não tente retomar a aba.
6. Erro "terminal sem projeto" ou "sessão não encontrada": relate ao usuário; não improvise.
7. Logins são compartilhados entre projetos. Nunca faça logout nem limpe cookies sem pedido.
```

Aceitação da etapa: dois terminais do mesmo projeto, um com Claude Code e outro com Codex, cada
um abre e navega a própria aba; `browser_tab_list` de um não mostra a do outro; fechar um agente
não fecha abas nem o runtime (critérios em `impl/project-browser.md:373-376`, `:383`).

---

## 4. Segurança

Nunca fazer:

- Token ou credencial em stdout, em URL/query string, em JSON de discovery, em prompt, em skill,
  em bloco de configuração MCP, em arquivo de log ou em variável de ambiente de longa duração.
  O registro de discovery já não carrega token (`app/src/local_control/mod.rs:58-59`,
  `:287-305`); as ações `browser.*` devolvem só IDs opacos.
- CDP cru em `0.0.0.0` ou em qualquer endereço que não seja loopback — e, em produção, nem em
  loopback: porta local não é autenticação (`impl/project-browser.md:312`).
- Repassar ao agente um `cdp_call` genérico, ou aceitar nome de método vindo do cliente.
- Ponte JS privilegiada da página para o host. Manter `AreHostObjectsAllowed = false` e
  `IsWebMessageEnabled = false` (`browser.rs:253-258`) e não introduzir `ExecuteScript` com dados
  do control plane concatenados em código.
- Usar foco, janela ativa ou projeto selecionado para decidir o alvo de um agente.
- Abrir `file://`, `chrome://`, `edge://` ou esquemas externos a pedido de agente.
- Gravar screenshots ou snapshots de páginas autenticadas em diretório compartilhado ou em log.

Validação de Host/Origin: as ações `browser.*` herdam `validate_loopback_headers`
(`mod.rs:652-678`) por entrarem em `/v1/control`. Isso importa em dobro aqui: o navegador
embutido carrega páginas arbitrárias, e uma página maliciosa pode tentar `fetch` para
`127.0.0.1:<porta>`. O que a detém: todo pedido de browser leva `Origin` e é recusado; o `Host`
exato barra DNS rebinding; e o bearer não está ao alcance da página. Um futuro gateway WebSocket
(marco 2) precisa repetir as três verificações no handshake de upgrade e em `/json/*`, porque
WebSocket não está sujeito a CORS.

Revogação ao desligar Scripting:

- Já acontece para o transporte: `stop` derruba listener, broker, registro e credenciais
  (`mod.rs:173-177`), e `ensure_action_allowed` revalida a configuração a cada pedido
  (`bridge.rs:64`).
- **Falta** para o navegador: o coordenador não observa `LocalControlSettings`. Proposta:
  `BrowserCoordinator` assina a configuração e, ao desligar, chama `disconnect(session)` para
  toda sessão com `terminal_session_id: Some(_)` (`lib.rs:317-326`). Comandos já emitidos
  continuam rastreados até o callback (`command-drain.md:8-11`); abas, cookies e histórico ficam.
  Teste: lease ativo → desligar Scripting → `authorize(lease)` devolve `StaleLease`.
- Mesma chamada quando o terminal fecha, para não deixar lease órfão bloqueando a aba (`Busy`).

Limite a declarar ao usuário, sem suavizar: o isolamento é entre agentes cooperativos. Qualquer
programa rodando na mesma conta do Windows pode pedir credencial ao broker e alegar o UUID de
outro terminal. E o perfil é global: um agente que faz logout num site desloga todos os projetos
(`impl/project-browser.md:112-113`).

---

## 5. Perguntas abertas (só o dono responde)

1. **Primeiro marco sem Playwright é aceitável?** A recomendação entrega navegar, snapshot,
   clicar, digitar e screenshot por ferramentas do app; Playwright por CDP só chega com o gateway
   (semanas). A alternativa é aceitar a porta crua como modo de desenvolvimento explícito,
   desligado por padrão, sabendo que ela expõe todas as abas e o perfil logado a qualquer
   processo local.
2. **Autoriza implementar o control plane no Windows agora** (named pipe + ACL), sabendo que é
   código de segurança novo e pré-requisito de tudo?
3. **Quando o agente abre uma aba, a pane do navegador deve aparecer na janela** (sem roubar o
   foco do teclado) ou a aba fica em segundo plano até você abrir o navegador do projeto?
4. **Terminal fora de qualquer projeto, e terminal movido para outro projeto:** erro pedindo para
   abrir dentro de um projeto, ou um grupo "sem projeto"? E as abas já abertas acompanham o
   terminal ou ficam no projeto antigo?
5. **Quando o terminal fecha, o que acontece com as abas do grupo dele?** Fecham, ficam como
   grupo arquivado do projeto, ou passam para o grupo manual?

---

## Apêndice: verificado × proposta

Verificado por leitura: todo o fluxo do `warpctrl` (1.1); API do coordenador e do modelo (1.2);
host WebView2, porta opcional e ausência de `cdp_call` (1.3); control plane desligado no Windows,
despacho síncrono e `session_id` = `PaneId` (1.4); as cinco peças da cadeia de identidade (2.1);
ausência de caminho "como agente" no coordenador; ausência de observação de Scripting pelo
coordenador; `rmcp` como dependência do workspace.

Não verificado (hipóteses): comportamento de página oculta para pintura, screenshot e entrada
sintética por CDP; variante de chamada CDP com `sessionId` e transporte não-TCP no WebView2;
herança de ambiente por servidores MCP no Claude Code e no Codex; efeito de `AttachConsole` em
stdio redirecionado; estabilidade do UUID do terminal após restauração.

Proposta: tudo nas seções 2.2, 3, o item de revogação da seção 4 e os contratos JSON.
