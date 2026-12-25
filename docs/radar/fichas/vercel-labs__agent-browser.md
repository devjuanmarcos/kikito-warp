# vercel-labs/agent-browser

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 56824 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | Rust (linha de comando e processo de fundo), CDP direto |
| Windows | sim: o README publica binário para Windows x64 |

## O que é
Linha de comando em Rust, com servidor MCP, que dá ao agente um navegador comandado passo a passo. É a referência mais próxima do Kikito: mesma linguagem e CDP sem Playwright.

## Como funciona
Cada `--session` tem um processo de fundo (`cli/src/native/daemon.rs`) que mantém a conexão CDP (`cli/src/native/cdp/client.rs`). Os comandos passam por `cli/src/native/actions.rs`; abas e emulação ficam em `cli/src/native/browser.rs`. O MCP (`cli/src/mcp.rs`) traduz ferramentas para a linha de comando.

## Respostas às perguntas

**Abas por agente.** Cada sessão abre um navegador próprio. Quando várias dividem um navegador por `--cdp`, `--pin-tab` prende a sessão à sua aba:
- o vínculo fica em disco, por `targetId` (`cli/src/native/tab_binding.rs`);
- sem vínculo, abre aba nova em vez de adotar uma;
- aba fechada devolve `tab_gone`, sem passar para outra;
- trocar para a aba presa de outra sessão, ou fechá-la, devolve `tab_locked` com o nome do dono;
- o vínculo só vale com o processo dono vivo, e `close` o solta.

Sem `--pin-tab`, o padrão antigo continua: as sessões colidem. O processo de fundo sai após 1 h sem uso, exceto em navegador com janela ou conectado pelo usuário.

**Ferramentas.** São mais de 150 no MCP, com prefixo `agent_browser_`, divididas em perfis para o modelo não receber todas:

| Perfil | Conteúdo |
|---|---|
| core (padrão) | open, read, snapshot, back, forward, reload, click, fill, type, press, select, check, esperas, screenshot, eval, abas básicas, diálogos, close |
| network | route, unroute, requests, request, har_start/stop, set_headers, set_credentials, set_offline |
| state | cookies_*, storage_*, state_*, auth_*, session_*, profiles, skills_* |
| debug | console, errors, highlight, inspect, trace, profiler, record, a11y, pdf, download, upload, clipboard, doctor |
| tabs | tab_new, tab_list, tab_switch, tab_close, tab_keep, window_new, frame_*, dialog_* |
| mobile | set_viewport(largura, altura, escala), set_device, set_geo, set_media, tap, swipe, mouse_* |
| react, webmcp | árvore do React, renders, vitals; ferramentas da própria página |

Há ainda diff_snapshot, diff_screenshot, diff_url, batch, find e flow_*.

**Emulação.** `Emulation.setDeviceMetricsOverride`, `setUserAgentOverride`, `setEmulatedMedia`, `setTimezoneOverride`, `setLocaleOverride`, `setGeolocationOverride` e toque por `set device` (`cli/src/native/browser.rs`). Não encontrei CPU lenta nem perfis de rede além de offline. Persiste entre comandos porque o processo mantém a conexão; abas novas herdam os ajustes antes do primeiro documento.

**Leitura.** `cli/src/native/snapshot.rs`: refs `@e1`, só elementos interativos com `-i`, escopo por seletor, iframes até 4 níveis e `--delta`. A ref morta não é reaproveitada.

**Esperas.** Por texto, seletor, endereço, função ou carga. Cliques esperam a rolagem parar por até 3 s (`cli/src/native/scroll_settle.rs`). Downloads terminados antes do pedido são lembrados (`cli/src/native/downloads.rs`).

**Conexão CDP.** `--cdp` aceita porta, HTTP ou WebSocket (`cli/src/native/cdp/discovery.rs`). Aba nova usa `Target.createTarget` e `Target.attachToTarget` com `flatten`. Não há menção a WebView2 no código lido; o caso vizinho documentado é o Electron (`skill-data/electron/SKILL.md`).

**Instruções ao agente.** `skill-data/core/SKILL.md` é servida pelo próprio programa (`skills get core`), logo combina sempre com a versão instalada. Referências longas saem uma a uma.

## O que aproveitar no Kikito

### Aba presa ao agente, com erro próprio
- **O que a pessoa ganha:** um agente nunca navega nem fecha a aba de outro, mesmo depois de reiniciar.
- **Como fizeram:** arquivo por sessão com `targetId`, endereço sem parâmetros e a marca de preso; gravação atômica. `cli/src/native/tab_binding.rs`
- **Detalhe que importa:** arquivo corrompido é erro, não "primeira vez". Tratar como novo tiraria a proteção sem aviso.

### Agir e já receber a mudança
- **O que a pessoa ganha:** uma chamada no lugar de duas a cada clique.
- **Como fizeram:** `--observe` espera, por tempo curto, os pedidos que a ação iniciou e devolve a diferença, os pedidos pendentes ou com falha e os erros da página. `cli/src/native/observe.rs`
- **Detalhe que importa:** conta só os pedidos da própria ação. Esperar rede parada falha em página com WebSocket.

### Clique conferido pelo navegador
- **O que a pessoa ganha:** acerta em iframes, até de outro site, e não clica no que está por cima.
- **Como fizeram:** o ponto vem da geometria do navegador, e ele mesmo diz qual elemento receberia o toque. `cli/src/native/click_point.rs`
- **Detalhe que importa:** o ponto verificado é o mesmo ponto pressionado. Recalcular entre os dois reabre a falha.

### Aba viva, lenta ou congelada
- **O que a pessoa ganha:** a aba de fundo que importa segue rodando; as outras não gastam CPU.
- **Como fizeram:** `tab keep live` liga foco emulado; `frozen` usa `Page.setWebLifecycleState`. `cli/src/native/browser.rs`
- **Detalhe que importa:** congelar aba ainda visível a deixa presa como oculta; eles esperam `visibilityState` virar `hidden`. Aba congelada é descongelada antes de sair.

### Aba que não responde
- **O que a pessoa ganha:** erro claro no lugar de espera longa.
- **Como fizeram:** sondam a página com tempo curto e devolvem `page_wedged`. Aba descartada é reativada e a resposta diz `revived`. `cli/src/native/browser.rs`
- **Detalhe que importa:** em navegador alheio, a aba travada não é trocada. O Kikito também libera abas ocultas, então o aviso de recarga é necessário.

### Ferramentas por perfil
- **O que a pessoa ganha:** o agente vê poucas ferramentas e acha as demais quando precisa.
- **Como fizeram:** o MCP liga só `core`; `agent_browser_tools_profiles` lista o resto. `cli/src/mcp.rs`
- **Detalhe que importa:** a lista é paginada e cada perfil tem descrição própria.

## Ressalvas
- Trocar de aba chama `Page.bringToFront`, e abrir usa `Target.createTarget` sem pedir segundo plano. No Kikito isso tomaria a tela.
- A trava vale só entre sessões da ferramenta. O teste `cli/tests/cli_integration/pin_tab_cli.rs` fecha a aba presa por `/json/close`: porta CDP aberta contorna qualquer dono.
- `actions.rs`, `browser.rs` e `mcp.rs` têm perto de 10 mil linhas cada; adaptar trechos, não módulos.
