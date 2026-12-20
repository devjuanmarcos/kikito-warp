# Navegador do Kikito: plano de implementação da interface (pixel perfect)

Complementa `impl/project-browser.md` e `docs/project-browser/pane-integration.md`. Referência visual: canvas
"Kikito Terminal — Design System + Navegador" (https://claude.ai/artifact/8jinpsxGqwTXLDqCWm2JLJ), artboards 01–10.
Este plano **reaproveita** o que já existe; nada aqui troca o motor nem refaz o coordenador.

## 0. Contrato pixel perfect (vale para todas as fases)

- **O artefato é a fonte da verdade visual.** Código que diverge do artboard é defeito do código. Se o artboard
  estiver errado ou faltar um estado, **corrige-se o artefato primeiro**, depois o código. Nunca "decidir no código".
- Os artboards são HTML/CSS com medidas explícitas (`kikito.css` + `project/*.dc.html` do canvas). Cada fase extrai
  daí uma tabela de medidas (altura, padding, gap, raio, cor-token, fonte/peso) para `docs/project-browser/ui-spec/`
  e o teste visual compara contra ela. Sem medida registrada, o elemento não está "pronto".
- Medidas do chrome novo (do artefato): grupos 30 px · abas do navegador 34 px (aba 26) · endereço 40 px
  (omnibox 28, botões 28) · barra do dispositivo 36 px · banner 32 px · chip de grupo 22 px · lease 24 px ·
  painel de inspeção 420 px · popover de captura 320 px. Base herdada do workspace: 64 / 248 / 34.
- Gate por fase: captura nativa no mesmo viewport (1280×800), tema e fixture do artboard; diff ≥ 98 % com máscara
  só na área da página web; geometria e contagem de elementos conferidas; hover, foco, menu aberto e erro capturados.
- **Pendência do próprio artefato (antes da Fase 1):** o canvas ainda não foi aberto nem renderizado, os ícones são
  aproximados e a logo KT é placeholder. A primeira tarefa é abrir o canvas, corrigir o que estiver quebrado, trocar
  ícones pelos SVG do ZIP e só então congelar as medidas.

## 1. O que já existe e será reutilizado

| Peça pronta | Onde | Uso na UI |
| --- | --- | --- |
| Modelo de grupos/abas/leases, snapshot | `crates/project_browser` | Fonte única de abas, grupos, lease, zoom, pin |
| Resolvedor de endereço/busca | `crates/project_browser/src/omnibox.rs` (`address`) | Texto digitado na omnibox |
| Persistência SQLite + fila | `crates/persistence/src/project_browser.rs`, `app/src/persistence` | Sem trabalho novo para abas |
| Coordenador (singleton) | `app/src/browser.rs` (`BrowserCoordinator`) | `model()`, `is_saving_metadata()`, `metadata_error()` alimentam estados |
| Operações duráveis | `app/src/browser/operations.rs` | `open_project_tab`, `select_project_tab`, `navigate_project_tab`, `close_project_tab`, `return_tab_control` |
| Controles de navegação | `app/src/browser/controls.rs` | Voltar, avançar, recarregar, parar |
| Eventos nativos | `app/src/browser/events.rs` | URL/título/erro de documento em tempo real (`native_navigation_state`, `native_document_error`, `retry_native_document`) |
| Páginas nativas | `app/src/browser/native.rs` | `request_native_page`, `native_page`, `retire_native_page` |
| Host WebView2 | `crates/warpui/src/windowing/winit/browser*.rs` | bounds, visibilidade, foco, `open_dev_tools`, entrada (`BrowserInputSurface`) |
| Componentes do chrome do workspace | `app/src/workspace/view/local_workspace/{ws_style,project_tabs,project_sidebar,org_rail,context_menu,dialog_ui}.rs`, `app/src/ui_components/{buttons,menu_button,dialog,tab_selector,icon_with_status,color_dot}.rs` | Botões, abas, menus, diálogo, tooltip |
| Editor de texto de envio | `app/src/view_components/submittable_text_input.rs` | Omnibox |

## 2. Mapa canvas → código

| Artboard / componente | Implementação |
| --- | --- |
| 01 Fundamentos | Nenhum token novo. Usar `Appearance::theme()` e `ws_style.rs` (fg 5/10/15/20%, accent-overlay, neutral-1…4). **Proibido** hex fixo; alpha sobre o fundo correto. |
| 02 Aba do navegador (26 px, 72–200) | Reusar a aba de `project_tabs.rs`; variante com ícone globo/robô. Não criar segundo desenho de aba. |
| 02 Chip de grupo (22 px) | Peça pequena local em `app/src/browser_ui/group_chip.rs` (não existe equivalente). |
| 02 Omnibox (28 px, pílula) | `submittable_text_input` com moldura própria; cadeado/ícone de estado; foco accent. |
| 02 Indicador de lease | Peça local `lease_chip.rs`; texto sempre presente (acessibilidade). |
| 02 Banner (32 px) | Peça local `banner.rs`; usado por lease, renderer caiu, login global. |
| 03/04 Pane | Novo `IPaneType::Browser` conforme `pane-integration.md` (lista de arquivos lá). |
| 04 Menu do navegador | Menu existente (186 px padrão; 232 px com atalhos) a partir de `menu_button.rs`/`context_menu.rs`. |
| 05 Terminal + navegador | Split do sistema de panes existente; **sem** gerenciador novo. |
| 06 Estados | Um `BrowserEmptyState` único dirigido por enum; mensagens por código (`runtime_ausente`, `tls_invalido`…). |
| 07 Settings › Navegador | Nova página em `app/src/settings/` + entradas na Command Palette (regra do AGENTS.md para toggles). |
| 08 Responsivo | Ver §4. |
| 09 Inspecionar | Ver §5. |
| 10 Figma Capture | Ver §6. |

Módulo novo: `app/src/browser_ui/` (feature `project-browser`), irmão de `app/src/browser/`.
Regra de ouro: **não alterar tema, fontes, botões globais nem terminais** para estilizar o navegador.

## 3. Fases (cada uma termina com comparação visual ≥ 98 % + fluxo funcional)

Segue o princípio de paridade de `docs/design-harvest/kikito-workspace/00-overview.md`: mesmo viewport 1280×800,
mesmo tema, fixtures fixas, máscara só na área da página web (conteúdo variável).

**Fase 0 — Pré-requisitos já abertos (bloqueiam a UI)**
- Fechar gates pendentes de `progress.md`: reentrada do ponteiro (`input-gate.md`), DPI, IME, intermitência de localStorage.
- Resolver terminal → projeto (UUID do shell → pane → projeto). Sem isso o grupo por agente não existe.
- Critério: probe composto passa clique, teclado e wheel sob overlay.

**Fase 1 — Pane + barra mínima (artboards 03, 04)**
- `IPaneType::Browser`, `PaneContent`/`BackingView`, restauração, título/ícone em `vertical_tabs.rs`, `launch_config.rs`.
- Barra: voltar/avançar/recarregar/parar (`controls.rs`), omnibox (`omnibox::address` → `open_project_tab`/`navigate_project_tab`), abas do navegador, botão nova aba.
- Geometria real da pane → `BrowserInputSurface` + `request_native_page`; criar oculto e exibir após posicionar.
- Entrada: botão "Navegador" no menu overflow da linha do projeto e atalho; aba "Navegador" na barra do projeto.
- Aceite: captura nativa vs artboard 04 (sem menu aberto), geometria medida (34/30/34/40 px), foco Ctrl+L/T/W.

**Fase 2 — Grupos e agentes (artboard 05, componentes 02)**
- Chips de grupo, "Visão do projeto", lease chip + banner, "Assumir/Devolver" (`return_tab_control`, takeover humano).
- Blindar: trocar de projeto/grupo não troca a automação em curso (regra 8 do spec).
- Aceite: quatro grupos simultâneos sem trocar seleção alheia (já coberto no modelo; falta teste GUI).

**Fase 3 — Menu, histórico, downloads, estados (artboards 04 menu, 06)**
- Menu completo; histórico global (tabela `browser_history` ainda inexistente: migration nova); downloads (metadados mínimos).
- `BrowserEmptyState` ligado a `metadata_error`, `native_document_error`, erros de runtime. Popups OAuth herdam grupo do opener.

**Fase 4 — Settings e instruções para LLM (artboard 07)**
- Página Settings, Command Palette, "Copiar instruções para minha LLM" e "Copiar configuração MCP" (sem segredo).
- Depende do gateway CDP e de `kikito-browser mcp` (itens 5–6 de `progress.md`); a UI exibe só o que o backend comprova.

**Fase 5 — Ferramentas de desenvolvedor (novas)** — §4 a §6, após fase 1 estável.

**Fase 6 — Verificação final**
- Matriz visual de estados (baseline, hover, selecionado, menu, vazio, erro) por artboard, evidências em `docs/project-browser/evidence/`.
- Medição CPU/RAM vs Opera nas mesmas páginas.

## 4. Responsivo (artboard 08)

- Viewport emulado = **tamanho do retângulo nativo** dentro do palco, não redimensionar a janela. A área da página é centralizada com zoom "Ajustar".
- Preferir resize real do `ICoreWebView2Controller` (bounds) + `Emulation.setDeviceMetricsOverride` (largura, altura, DPR, mobile) via CDP do controller. Aplicar por aba, descartar ao sair do modo.
- Barra de breakpoints: presets 320/375/768/1024/1280/1440 fixos na v1. Ler `tailwind.config`/CSS do projeto é **melhoria posterior** (não verificado como viável).
- Estado (largura, altura, DPR, ativo) vive no `BrowserCoordinator` como estado de UI da aba; **não** persiste no snapshot v1 sem versionar o schema.
- Risco: com `Emulation` ativo, agentes veem o viewport emulado; mostrar o modo no lease chip.
- Aceite: 375 px renderiza media queries mobile do app de teste; rotação troca L×A; sair restaura bounds.

## 5. Inspeção de elemento (artboard 09)

- **v1 barata:** botão que chama `BrowserPage::open_dev_tools` (já existe). Entrega Elementos/Console/Rede completos do WebView2 em janela própria.
- **v2 (o design do canvas):** painel acoplado em WarpUI usando CDP: `Overlay.setInspectMode` para escolher na página, `DOM.getDocument/describeNode`, `CSS.getMatchedStylesForNode`, `DOM.getBoxModel`, destaque via `Overlay.highlightNode`. Escopo mínimo: árvore DOM, Estilos, caixa (margem/padding/conteúdo), Console e Rede somente leitura.
- "Copiar seletor" e "Enviar ao agente" (referência do nó) dependem do gateway CDP com escopo; sem ele, ficam ocultos.
- CDP do inspetor **não** deve usar a porta crua entregue a agentes; passa pelo mesmo gateway/escopo da aba.
- Aceite v1: DevTools abre na aba certa (`devtools_target_id`). Aceite v2: seleção por clique destaca e sincroniza a árvore.

## 6. Figma Capture (artboard 10)

- Fluxo do usuário no Opera: abrir captura → "Abrir captura" → colar no Figma (print enviado).
- Hipótese de implementação, **não verificada**: capturar a aba por CDP (`Page.captureScreenshot` para imagem; DOM/estilos para camadas editáveis) e copiar para a área de transferência. Falta comprovar o formato que o Figma aceita ao colar e se o script oficial de Figma Capture roda no WebView2 com `AddHostObject` desativado.
- **Passo 0 (spike curto, antes de qualquer UI):** descobrir no Opera do usuário qual extensão/mecanismo gera a captura e o que vai para o clipboard; testar colar no Figma a partir de imagem simples.
- Modos da UI: Viewport, Página inteira, Seleção; respeita largura do modo responsivo.
- Se só imagem for viável, entregar v1 como "copiar screenshot" e registrar a limitação em vez de prometer camadas editáveis.

## 7. Segurança e regras que a UI não pode quebrar

- Nenhum segredo CDP na UI, no clipboard ou em instruções para LLM.
- Páginas web nunca ganham ponte para o terminal (objetos de host continuam desativados).
- Takeover humano pausa o lease e respeita drenagem (já no modelo).
- Cookies/histórico globais: botões de limpar sempre separados e com confirmação (diálogo de 420 px do kit).
- Foco: `MouseStateHandle` criado uma vez no construtor da view, nunca no render.

## 8. Testes e verificação

- Unitários de view por render-to-lines/estruturas, arquivos `*_tests.rs` ao lado de cada módulo novo.
- Visual: harness existente em `docs/design-harvest/kikito-workspace/harness/` (`native_*.ps1`, `compare.py`) estendido com `native_browser_*.ps1`.
- Sequência de validação do AGENTS.md: checks direcionados → testes → Clippy do pacote → formatadores por último. Sem presubmit completo.

## 9. Riscos / decisões abertas

1. Login Google em webview embutido (gate de produto; saída = navegador externo, já desenhada no estado `login_bloqueado`).
2. Formato do Figma Capture (spike §6).
3. Emulação de dispositivo × visão do agente (§4).
4. Hack não carrega no canvas; no app já existe a fonte mono nativa: usar a do app.
5. Ícones do canvas são aproximados: mapear para `warp_core::ui::Icon` e, onde faltar, usar os SVG do ZIP original.
6. Compilação fria do app leva ~29 min; planejar builds incrementais por fase.
