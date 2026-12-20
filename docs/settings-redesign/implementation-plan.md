# Plano de implementação — nova tela de Configurações (pixel perfect)

Base: árvore de trabalho em `main` em 2026-12-02, auditoria `docs/settings-redesign/audit.md`, artboards
`Config-Geral`, `Config-Agentes`, `Config-Atalhos`, `Config-Sobre` (1280×800) e `kikito.css` do
canvas "Kikito Terminal — Design System + Navegador" (página "Configurações", boards C1–C4).
Plano escrito sem compilar nem alterar código. `sv/` = `app/src/settings_view/`.

---

## 0. Achados que mudam o plano (além da auditoria)

1. **A paleta de comandos das páginas ocultas está quebrada, não "funcionando".** As entradas são
   registradas para todas as páginas (`sv/mod.rs:682-698`), mas a ação cai em
   `WorkspaceAction::DispatchToSettingsTab` (`app/src/workspace/view.rs:29464-29467`) → handler do
   `SettingsView`, que procura a página com `self.settings_page(SettingsSection::Features)`
   (`sv/mod.rs:2064-2073`). Como o `retain` do OSS (`sv/mod.rs:1410-1420`) removeu a página, o
   resultado é `None` + `log::warn!("settings section Features not found")` e o toggle não acontece.
   Vale para Recursos, Privacidade, Warpify, Agentes de CLI e Editor. Corrigir isso é efeito
   colateral gratuito da Fase 2 (as views de origem voltam a existir no OSS).
2. **Os widgets são tipados pela view da página** (`trait SettingsWidget { type View }`,
   `sv/settings_page.rs:2134-2190`) e leem estado dela (`&view.new_tab_placement_dropdown`,
   `view.button_mouse_states`, ações `FeaturesPageAction::*`). "Mover um widget" de página
   significa mover struct + campos de estado + variantes de ação + roteamento da paleta. Isso pesa
   na decisão de estratégia (§1).
3. **Toda linha passa por poucas funções**: `render_body_item` (111 chamadas), `build_toggle_element`,
   `render_dropdown_item` (27), `ui_builder.switch(...)` (110 em `sv/`), `render_sub_header` e o laço
   de categorias de `PageType::render_page` (`sv/settings_page.rs:1830-1947`). Restilar essas funções
   repinta ~90% das linhas sem tocar nos widgets.
4. **O switch atual não atende 32×18**: trilho = `2 × altura` e o polegar ocupa a altura toda, sem
   recuo (`crates/warpui_core/src/ui_components/switch.rs:16, 222-235, 292-301`); cor do trilho
   desligado fixa `TRACK_COLOR = #AAAAAA` (`:20`). É preciso um switch novo (§2.3).
5. **Projeto aberto continua com sidebar de projetos ao abrir Configurações**:
   `should_render_project_sidebar` só olha `selected_organization()`
   (`app/src/workspace/view/local_workspace/mod.rs:79-81, 172-183`). O artboard mostra trilho +
   coluna de settings, sem sidebar de projeto.
6. **Default do enum é `Account`** (`sv/mod.rs:313-315`); a restauração usa
   `from_slug(...).unwrap_or_default()` (`app/src/persistence/sqlite.rs:2554`). No OSS o filtro de
   `initial_page` (`sv/mod.rs:1484-1494`) mascara isso; a nova estrutura precisa trocar o default
   para `General`.
7. **Divergências do design com o modelo** (decidir antes da Fase 3/7):
   - "Janela dedicada: Desligada / Topo / Centro" — `QuakeModePinPosition` só tem
     `Top/Bottom/Left/Right` (`app/src/root_view.rs:250-256`). Proposta: `Desligada | Topo | Base`
     e Esquerda/Direita num select "Mais posições" (ou aceitar só Topo/Base).
   - Nome do servidor MCP: artboard usa `kikito` (`claude mcp add kikito -- kikito-browser mcp`,
     `[mcp_servers.kikito]`); `docs/project-browser/agent-access-plan.md` (Passo 4c) usa
     `kikito-browser`. Escolher um (recomendo `kikito`, curto, e o binário continua
     `kikito-browser`) e usar a mesma constante nos dois textos copiados.
   - Os três pontos no topo do trilho do artboard são cromado de macOS; no Windows os controles de
     janela ficam à direita da topbar (já desenhados). Ignorar os pontos no gate visual.
   - O artboard usa `--n1`… do tema escuro "Kikito"; o app usa o tema do usuário. Todos os tokens
     abaixo são derivados do tema (fundo/primeiro plano/acento), então o gate visual roda com o
     tema escuro padrão do Kikito.

---

## 1. Estratégia: trocar a casca e projetar as páginas existentes em seções novas

### Recomendação

**Reaproveitar o framework de páginas/widgets e trocar só a casca**, mais uma camada nova de
**seções projetadas**: cada `SettingsSection` nova (as 15 da IA) é montada a partir de *categorias*
de uma ou mais views de página existentes ("views de origem"). Nada de reescrever widgets nem
mover structs entre arquivos na primeira leva.

Como funciona:

- `Category` ganha a seção de destino: `Category::new("Inicialização", widgets).in_section(SettingsSection::General)`.
  Uma view de origem (ex.: `FeaturesPageView`) passa a alimentar várias seções (Geral, Terminal,
  Entrada e edição, Notificações, Sistema).
- O `SettingsView` vira o **host da seção**: desenha cabeçalho (título 20/26 + descrição 13/18),
  rolagem única, largura máxima 760 e paddings 28/32/40; dentro dele empilha o *corpo* de cada view
  de origem daquela seção, em ordem. Cada view de origem aparece no máximo uma vez por quadro, então
  `ChildView` continua válido.
- Views de origem ganham "modo corpo": `View::render` devolve só as categorias da seção ativa, sem
  rolagem nem título (`PageType::render_section_body`). Páginas próprias (Atalhos, Sobre, Agentes,
  Navegador, Projetos, Controle de versão) também renderizam corpo hospedado.
- Busca: cada view de origem continua com `update_filter` (filtro por widget); o host soma por
  seção com `PageType::match_data_for(section)`. Contadores e "nenhum resultado" ficam iguais.
- Paleta: o roteamento passa a localizar a **view de origem** e não a seção
  (`SettingsAction::FeaturesPageToggle` → view `Features`, que agora sempre existe), corrigindo o
  achado 0.1 sem tocar nas ~60 entradas.

### Por que não reescrever

| Critério | Casca + projeção | Reescrever páginas por seção |
|---|---|---|
| Linhas tocadas nos widgets | ~0 (só copy/ajuda e casos especiais) | milhares (`features_page.rs` 7 897, `appearance_page.rs` 5 620) |
| Ações/paleta | inalteradas; só o roteador muda | renomear `FeaturesPageAction`, reescrever `init_actions_from_parent_view` |
| Busca (`search_terms`) | intacta | reescrever ou copiar |
| Risco de regressão funcional | baixo (mesmo código de setting) | alto |
| Paralelismo | alto: cada view de origem é um dono | baixo: todos mexem em tudo |
| Custo depois | dá para migrar widgets aos poucos, seção por seção, se quiser | — |

### Riscos e como contê-los

| Risco | Contenção |
|---|---|
| **Slugs** (`SettingsSection::slug`/`from_slug`, `sv/mod.rs:386-452`; usados por `app/src/persistence/sqlite.rs:1567, 2554` e `app/src/local_control/handlers/app_state.rs:684`) | Slugs existentes **não mudam** (`About`, `Appearance`, `Keyboard shortcuts`, `Privacy`, `Editor and Code Review`). Seções novas ganham slugs novos. Slugs de páginas absorvidas resolvem para a seção nova em `from_slug` (tabela em §3.3). Testes em `sv/mod_tests.rs:122-330` são estendidos, não apagados. |
| **Restauração de sessão** | `from_slug(...).unwrap_or_default()` com default = `General`. Seções que deixam de existir (Conta, Times…) caem em `General` sem pânico. Teste de unidade: todo slug antigo resolve para seção navegável no OSS. |
| **`warpctrl surface.settings.open --page`** | Mesmo vocabulário de slugs; ganha os novos. A mensagem de erro de `app_state.rs:684` lista só os slugs navegáveis. |
| **Command Palette** | Nomes de bindings **não mudam** (são a chave do `keybindings.yaml`); só ação/rótulo. Ex.: `workspace:show_settings_features_page` (`app/src/workspace/mod.rs:1591-1594`) passa a abrir `General` com rótulo "Abrir configurações: Geral". Entradas novas para cada seção nova. |
| **Deeplinks** (`settings_widget_deeplink_target`, `sv/mod.rs:462-476`; `settings_section_for_simple_subpage`, `app/src/uri/mod.rs:1697-1705`) | `global_hotkey` → `General`; `cli_agents` → `Agents`. Ids de widget (`type_name`) não mudam porque os widgets não mudam. |
| **Chamadas `OpenSettings(SettingsSection::Warpify/Features/CodeIndexing/...)`** (`app/src/terminal/view.rs:10492, 11135, 13755, 15010, 26536, 28438`; `workspace/mod.rs:1593-1677`; `code_review_view.rs:828`; `telemetry_banner.rs:140`; `agent_input_footer/mod.rs:2873`) | `SettingsSection::canonical()` (redireciona legado → novo) chamado em `set_and_refresh_current_page_internal` (`sv/mod.rs:2075`). Nenhum chamador precisa mudar na Fase 2; a limpeza (Fase 11) troca as constantes. |
| `scroll_to_widget` hoje usa a rolagem da página | Passa a usar a rolagem do host (`SettingsView.section_scroll_state`), com o mesmo `ScrollTarget { position_id }`. |
| Testes de integração que clicam na nav (`crates/integration/src/test/settings_navigation.rs`, `session_restoration.rs`, `app/src/integration_testing/settings/step.rs`) | `nav_page_position_id` continua derivado da variante. Atualizar listas esperadas na Fase 2. |
| Canais não-OSS (o código do Warp completo continua compilando) | A projeção vale para todos os canais; a lista de nav do Warp completo (`sv/mod.rs:1430-1468`) fica como está até a Fase 11, que remove o que é morto. |

---

## 2. Mapa medida a medida: canvas → WarpUI

### 2.1 Tokens (de `kikito.css` `.kt`) → tema

Todos derivados de `WarpTheme`, sem hex fixo, usando os helpers que já existem em
`app/src/workspace/view/local_workspace/ws_style.rs:73-81` (`fg_overlay`, `neutral`).

| Token CSS | Valor escuro | WarpUI |
|---|---|---|
| `--bg` | #050505 | `theme.background()` |
| `--n1/n2/n3/n4` | #121212/#1E1E1E/#2B2B2B/#373737 | `neutral(theme, 5/10/15/20)` |
| `--fg1/fg2/fg3/fg4` | branco 5/10/15/20 % | `fg_overlay(theme, 5/10/15/20)` |
| `--outline` | branco 10 % | `fg_overlay(theme, 10)` (≡ `theme.outline()` hoje; usar o overlay para bater no claro também) |
| `--t-main/t-sub/t-hint` | 90/60/40 % | `theme.foreground().with_opacity(90/60/40)` |
| `--accent` | #19AAD8 | `theme.accent()` |
| texto sobre acento | #031318 | `neutral(theme, 4)`/`theme.background()` (constante `ON_ACCENT` documentada) |
| `.tag.ok` | borda verde 50 %, texto #5FCB8E | `theme.ui_green_color()` (`crates/warp_core/src/ui/theme/color.rs:147`) com opacidade 50 % na borda |
| `.tag.warn`/conflito | borda amarelo 50 %, texto #F0C062, fundo de linha amarelo 8 % | `theme.ui_yellow_color()` (`color.rs:143`) 50 % / 8 % |
| `.btn.danger` | #F0705F | `theme.ui_error_color()` (`color.rs:139`; ver `ui-spec/07-config.md`, que aceita hex fixo; preferir tema) |
| `--sans` | Roboto | `appearance.ui_font_family()` (Roboto embutido com Regular/Medium/Semibold/Bold, `app/src/appearance.rs:309-330`) |
| `--mono` | Hack | `appearance.monospace_font_family()` |
| peso 600 | — | `Weight::Semibold` (há `RobotoFlex-Semibold.ttf`; padrão já usado em `app/src/browser/view.rs`) |

`letter-spacing` (.02/.04em do overline) não existe no `Text` da WarpUI → **desvio aceito**:
overline renderizado em maiúsculas (`to_uppercase()`), 10/12, sem tracking.

### 2.2 Casca

Janela 1280×800: trilho 64 + borda 1 (`RAIL_TOTAL_WIDTH = 65`, `local_workspace/mod.rs:26`) →
coluna de 1215. Topbar 34 (`BAR_HEIGHT`, `project_tabs.rs:25`). Abaixo: `snav` 232 + `spage` 983;
`spage-inner` com `max-width 760` centralizado (Geral/Agentes/Sobre) ou 840 (Atalhos).

| Elemento (classe) | Medida no canvas | Implementação WarpUI | Onde |
|---|---|---|---|
| Topbar de settings | 34, padding 0 8, gap 8, fundo n1, borda inferior outline; "Configurações" 600 12px com padding-left 4; launcher 240×24 "Buscar projetos e abas…"; controles de janela 3×46 | Reescrever `render_settings_bar` (`project_tabs.rs:331-345`): título Semibold 12 + `Expanded` + `search_pill(...)` (já existe em `project_tabs.rs:362+`, abre Home) com largura fixa 240 + `bar_frame` existente. O "X" sai (o artboard não tem; fechar = Esc/Ctrl+W, e o trilho marca o ícone ativo). | `app/src/workspace/view/local_workspace/project_tabs.rs` |
| Sidebar de projeto oculta com settings aberto | — | `if settings_open { não adiciona project_sidebar }` em `local_workspace/mod.rs:172-183`; `maximum_source_control_width` não é afetado. | `local_workspace/mod.rs` |
| Marcador do trilho no ícone de Configurações | `railmark` 3×24, raio 0 3 3 0, cor fg, `top:8` | `org_rail.rs:154-160` recebe `settings_open` e desenha o marcador (mesmo componente do org ativo). O botão passa a abrir `ShowSettings` (seção padrão `General`), não `Appearance`. | `org_rail.rs` |
| `.snav` | 232, fundo n1, borda direita 1 outline, coluna | `SIDEBAR_WIDTH = 232.` substitui `SIDEBAR_WIDTH_DEFAULT/WITH_FOOTER` (`sv/mod.rs:148-168`) | `sv/mod.rs` |
| Busca da nav | wrapper padding 12 8 4; `input.sm` altura 28, padding 0 8, gap 8, borda 1 fg4, raio 4, fundo bg; ícone 14; placeholder "Buscar configurações" t-hint 12 | `render_search_editor` (`sv/mod.rs:2410-2447`) → `Container` com borda/raio/altura 28, `sized_icon(Icon::SearchSmall, t_hint, 14.)`, gap 8; placeholder do editor muda de "Buscar" (`sv/mod.rs:1366`) | `sv/mod.rs` |
| Lista | coluna, gap 1 | `Flex::column().with_spacing(1.)` dentro do `ClippedScrollable` atual | `sv/mod.rs:2530-2600` |
| `.snav-group` | padding 12 16 4, 10/12, maiúsculas, t-hint | `nav_group_label(label)` | novo em `sv/nav.rs` |
| `.navitem` | altura 30, margem 0 8, padding 0 10, gap 10, raio 4, borda 1 transparente; ícone 14; texto 12 t-sub, elipse | `render_nav_item(section, icon, badge, active, mouse)` com `Hoverable` (hover = fg2 sem borda, padrão `ghost_background` de `ws_style.rs:165-174`) | novo em `sv/nav.rs`, substitui `SettingsPage::render_page_button` (`sv/settings_page.rs:184-209`) |
| `.navitem.active` | fundo fg2, borda fg3, texto t-main **600** | idem com `Weight::Semibold` | `sv/nav.rs` |
| `.count` (badge "MCP") | margin-left auto, 10px t-hint | `Expanded` + texto 10. Durante a busca, o mesmo slot mostra o número de resultados (hoje concatenado ao rótulo por `MatchData::to_string`, `sv/settings_page.rs:1466-1473`) | `sv/nav.rs` |
| Rodapé | padding 8, borda superior outline; `btn.sm.naked` largura 100 %, alinhado à esquerda, altura 24, ícone arquivo 14 + "Abrir settings.toml" t-sub | Restilar `render_footer` (`sv/settings_file_footer.rs:100-140`) mantendo o alerta de erro; rótulo literal "Abrir settings.toml" | `sv/settings_file_footer.rs` |
| `.spage` / `.spage-inner` | fundo bg; max 760 (Atalhos 840); padding 28 32 40 (Agentes/Atalhos/Sobre: topo 24); gap 20 (Agentes/Sobre 16, Atalhos 14) | `SectionFrame { max_width, padding_top, gap }` por seção; substitui `MAX_PAGE_WIDTH = 800`/`PAGE_PADDING = 28` (`sv/settings_page.rs:67, 74`) | `sv/section_host.rs` (novo) |
| `.stitle` | 600 20/26 t-main | `Text` Semibold 20, altura de linha 26/20 | `sv/kt_style.rs` |
| `.sdesc` | 13/18 t-sub; gap 6 com o título | `Text` 13 | `sv/kt_style.rs` |
| `.sgroup` / `.sgroup-title` | coluna gap 8; título 600 12/16 t-main | `group_title(text)`; o título da `Category` vira `sgroup-title` (hoje `render_sub_header` 16px, `sv/settings_page.rs:257-310`) | `sv/settings_page.rs` |
| `.sbox` | borda 1 outline, raio 8, fundo fg1, `overflow hidden` | `settings_box(rows)`: `Container` com borda/raio/fundo; divisórias 1px outline entre linhas (equivale a `.srow + .srow { border-top }`) | `sv/kt_style.rs`; usado no laço de categorias de `PageType::render_page` |
| `.srow` | min 52, padding 10 14, gap 16, centro vertical; `.label` 13/18 t-main; `.help` 11/16 t-sub, margin-top 2 | `settings_row(label, help, trailing)`; `build_toggle_element` (`sv/settings_page.rs:894-949`) e `render_dropdown_item` (`:1013-1054`) passam a desenhar isso. Sai `HEADER_PADDING` inferior, `margin_right(100)` da descrição e `TOGGLE_BUTTON_RIGHT_PADDING` | `sv/settings_page.rs` |
| Linha compacta (Atalhos) | min 40, padding 6 14, rótulo 12 | `settings_row_compact` | `sv/kt_style.rs` |
| Linha de diagnóstico/pastas (Sobre) | min 36, padding 6 14 (pastas 6 8 6 14), chave 12 t-sub, valor mono 11 | `settings_kv_row`, `settings_folder_row` | `sv/kt_style.rs` |
| Rodapé informativo | ícone 12 + texto 11 t-hint, gap 6 | `page_hint(icon, text)` ("Cada opção também tem Ativar/Desativar na paleta de comandos.") | `sv/kt_style.rs` |

### 2.3 Controles

| Controle | Medida | Componente existente atende? | Decisão e assinatura |
|---|---|---|---|
| `.switch` | 32×18, raio 9, trilho n4 / acento; polegar 14, `top/left 2` (ligado `left 16`), polegar t-main / #031318 | **Não** (achado 0.4) | **Criar** variante no componente compartilhado: `Switch::with_track(width: f32, height: f32, thumb_inset: f32)` e `with_thumb_colors(off, on)` em `crates/warpui_core/src/ui_components/switch.rs`, mais `UiBuilder::kikito_switch(state: SwitchStateHandle) -> Switch` em `crates/warp_core/src/ui/builder.rs` (ao lado de `switch`, `:636-667`). Sem sombra e sem hover-border de 10px (`with_thumb_hover_border(10.)`). Hover: trilho +5 % de fg. Trocar `ui_builder.switch(` por `ui_builder.kikito_switch(` nas 110 chamadas de `sv/` (substituição mecânica por arquivo, cada view de origem com seu dono). Manter `role=switch` na acessibilidade se existir API. |
| `.select` | altura 28, padding 0 8 0 10, gap 8, raio 4, borda 1 fg4, fundo bg, 12px, `min-width 148` (96 no "60 s"), chevron 12 | **Sim, com estilo**: `Dropdown` tem `set_top_bar_height`, `set_border_radius`, `set_background`, `set_padding`, `set_font_size`, `set_border_width` (`app/src/view_components/dropdown.rs:355-400`) | **Criar** `fn apply_kikito_select_style<A>(dropdown: &mut Dropdown<A>, min_width: f32, ctx)` em `sv/kt_style.rs` e chamá-la onde cada view cria seus dropdowns (pontos de criação em `features_page.rs`/`appearance_page.rs`). Se `min-width` não for suportado, adicionar `Dropdown::set_top_bar_min_width(f32)` (pequeno, `dropdown.rs`). |
| `.seg` | contêiner padding 2, gap 2, raio 6, borda 1 outline, fundo bg; opção altura 22, padding 0 10, raio 4, 11px t-sub; selecionada fundo fg3, t-main | Parcial: `SegmentedControl` (`crates/warpui_core/src/ui_components/segmented_control.rs`) é uma `View` com raio 3/4 e padding fixos (`:210-330`) | **Criar** elemento sem estado: `pub(super) fn segmented<T: Copy + PartialEq>(options: &[(T, &str)], selected: T, mouse: &[MouseStateHandle], on_select: impl Fn(T) -> SettingsAction + 'static, appearance: &Appearance) -> Box<dyn Element>` em `sv/kt_style.rs`. Usado em "Janela dedicada" e onde hoje há rádio de 2–3 opções (Tipo de entrada, Formato do cursor). |
| `.tag` | altura 18, padding 0 6, raio 9, 10/18, borda 1 outline, t-sub; `.ok`, `.warn` | Não | **Criar** `fn tag(text: &str, tone: TagTone, appearance) -> Box<dyn Element>`; `enum TagTone { Neutral, Ok, Warn }` |
| `.lease` | altura 22–24, padding 0 8, raio 4, fundo acc2, borda acento, 11px | Não | **Criar** `fn lease_chip(text, appearance)` (mesmo arquivo) |
| `.code` | mono 12/18 (cartões: 11), fundo bg, borda 1 outline, raio 6, padding 10 12, t-sub, `white-space: pre` | Não (o `copyable_text_field` tem outro visual) | **Criar** `fn code_block(text: &str, font_size: f32, appearance) -> Box<dyn Element>` com `Text` mono sem soft-wrap e `Clipped` (elipse no cartão do Claude) |
| `.kbd` | altura 16 (Atalhos: 20, padding 0 6, 11px), padding 0 4, raio 3, fundo n3, 500 10px | Parcial: `ui_components/keyboard_shortcut.rs` | **Criar** `fn kbd_keys(keys: &[String], size: KbdSize, appearance)`; `enum KbdSize { Small /*16*/, Row /*20*/ }`. Converter `Keystroke` em rótulos PT/Windows ("Ctrl", "Shift", "Alt", "`") num helper testável `keystroke_labels(&Keystroke) -> Vec<String>`. |
| `.btn.sm` (outline/primary/naked/icon) | altura 24, padding 0 8, raio 4, 500 12px, gap 6, ícone 14; outline borda fg4; primary fundo acento texto #031318; naked hover fg2 | Parcial: `ws_style::secondary_button`/`naked_icon_button` (`ws_style.rs:177-246`) presos a `WorkspaceAction` | **Criar** `fn small_button(label: &str, icon: Option<Icon>, variant: ButtonKind, mouse: MouseStateHandle, on_click: impl Fn(&mut EventContext) + 'static, appearance) -> Box<dyn Element>`; `enum ButtonKind { Outline, Primary, Naked, NakedIcon, Danger }`. Para não duplicar, extrair `ghost_background`/`pressed` de `ws_style.rs` para `app/src/ui_components/kikito_style.rs` (pub(crate)) e fazer `ws_style.rs` e `sv/kt_style.rs` reexportarem. |
| `.gchip` (filtros de Atalhos) | altura 22, padding 0 8, raio 11, borda 1 outline, 11px t-sub; ativo fg2 + borda fg4 + t-main | Não | **Criar** `fn filter_chip(label, count: Option<usize>, active, tone, mouse, on_click, appearance)` |
| `.input` (busca de Atalhos) | altura 30, padding 0 10, gap 8, borda 1 fg4, raio 4 | `EditorView` single-line + moldura | `fn search_field_frame(editor: Box<dyn Element>, height: f32, appearance)` (reutilizada pela busca da nav com 28) |
| `.dot` | 8×8 círculo | Não (há `ui_components/color_dot.rs`) | Reutilizar `color_dot` se aceitar 8px; senão `fn status_dot(fill)` |
| Ícones da nav | 14px, traço 1.6 | `Icon` (`crates/warp_core/src/ui/icons.rs`) | Mapear: Geral `Sliders`, Aparência `PaintBrush`, Abas e layout `LayoutAlt01`, Notificações `Bell`, Sistema `Laptop`, Terminal `Terminal`, Entrada e edição `TerminalInput`, Editor de código `Code2`, Projetos `Folder`, Controle de versão `GitBranch`, Navegador `Globe`, Agentes `Agent`, Privacidade `Lock` (**criar `Shield`** em `bundled/svg/shield.svg` + variante, se quiser idêntico), Atalhos `Keyboard`, Sobre `Info`. |

Arquivo novo central: **`app/src/settings_view/kt_style.rs`** (tokens + primitivas acima), com
`mouse_state(kind, id)` no padrão thread-local de `ws_style.rs:20-29` para elementos sem estado de
widget. Testes unitários em `kt_style_tests.rs` para `keystroke_labels`, tokens e larguras.

---

## 3. Nova IA

### 3.1 Enum e ordem

Variantes novas em `SettingsSection` (`sv/mod.rs:312-339`); as antigas ficam até a Fase 11 como
aliases resolvidos por `canonical()`. Default passa a `General`.

```rust
pub enum SettingsSection {
    // Aplicativo
    #[default] General, Appearance, TabsAndLayout, Notifications, System,
    // Trabalho
    Terminal, InputAndEditing, EditorAndCodeReview /* rótulo "Editor de código" */, Projects, SourceControl,
    // Kikito
    Browser, Agents,
    // Mais
    Privacy /* rótulo "Privacidade e segurança" */, Keybindings, About,
    // Legado (removidos na Fase 11): Account, BillingAndUsage, Features, Referrals, Scripting,
    // SharedBlocks, Teams, WarpDrive, Warpify, WarpAgent, AgentProfiles, AgentMCPServers,
    // Knowledge, ThirdPartyCLIAgents, CodeIndexing, CloudEnvironments, WarpCloudAgentAPIKeys
}
```

`SettingsNavItem` (`sv/nav.rs`) ganha `Group(&'static str)`; a nav OSS
(substitui `sv/mod.rs:1424-1429`):

```
Group("Aplicativo"), General, Appearance, TabsAndLayout, Notifications, System,
Group("Trabalho"), Terminal, InputAndEditing, EditorAndCodeReview, Projects, SourceControl,
Group("Kikito"), Browser, Agents(badge "MCP"),
Group("Mais"), Privacy, Keybindings, About
```

Rótulos (`Display`, `sv/mod.rs:345-370`): Geral, Aparência, Abas e layout, Notificações, Sistema,
Terminal, Entrada e edição, Editor de código, Projetos e organizações, Controle de versão,
Navegador, Agentes, Privacidade e segurança, Atalhos de teclado, Sobre.

O `retain` OSS (`sv/mod.rs:1410-1420`) e o filtro de `initial_page` (`:1484-1494`) somem; no lugar,
`fn is_nav_section(section) -> bool` (OSS: as 15 acima) e `SettingsSection::canonical()`.

### 3.2 Conteúdo por seção (origem arquivo:linha → destino)

Cada linha abaixo é uma `Category` com `.in_section(...)`. "MOVER" = reetiquetar a categoria na
view de origem (o widget não muda de arquivo). "CRIAR" = widget novo.

**Geral** (artboard C1; descrição: "Como o Kikito Terminal abre, fecha e cria abas. Tudo aqui vale
para todas as organizações e projetos.") — view de origem `FeaturesPageView`
- Inicialização: `LoginItemWidget` `features_page.rs:4895` ("Iniciar com o Windows"),
  `SessionRestorationWidget` `:4652` ("Restaurar janelas, abas e painéis"),
  `QuitWarningModalWidget` `:4848` ("Avisar antes de sair"), `QuitWhenAllWindowsClosedWidget` `:4946`
  (só onde suportado), `DefaultTerminalWidget` `:5124`.
- Abas: `NewTabPlacementWidget` `:7424`, `UndoCloseWidget` `:5493` (select "60 s" + switch na
  mesma linha).
- Atalho global: `GlobalHotkeyWidget` `:5639` dividido em duas linhas (kbd + "Alterar" + switch;
  seg "Janela dedicada"); o painel de tamanho/tela da janela dedicada vira linha extra só quando a
  janela dedicada está ligada.
- Remover da UI: `DefaultSessionModeWidget` `:7460` (MORTO), `ShowChangelogWidget` `:4993` (MORTO),
  `NativeRedirectWidget` `:4591` (macOS).

**Aparência** — `AppearanceSettingsPageView`: Temas (`ThemeSelectWidget` `appearance_page.rs:2856`;
`CreateCustomThemeWidget` `:2817` **remover** — link morto), Texto (`TerminalFontWidget` `:4220`,
`NotebookFontSizeWidget` `:4478` com rótulo "Fonte de notebooks e Markdown", `MinimumContrastWidget`
`:4605`), Cursor (`CursorTypeWidget` `:4689` como seg, `BlinkingCursorWidget` `:4781`), Janela
(`CustomWindowSizeWidget` `:3157`, `WindowOpacityWidget` `:3280` com aviso traduzido e sem citar
"Features > System", `WindowBackdropWidget` `:3473`, `ZoomLevelWidget` `:5544`), Blocos
(`CompactModeWidget` `:4009`, `JumpToBottomOfBlockWidget` `:4057`, `ShowBlockDividersWidget` `:4106`),
Tela cheia (`AltScreenPaddingWidget` `:5435`).

**Abas e layout** — `AppearanceSettingsPageView`: Abas (`TabIndicatorWidget` `:4859`, `ZenModeWidget`
`:5402`, `TabCloseButtonPositionWidget` `:4826`, `PreserveActiveTabColorWidget` `:4904`,
`VerticalTabsWidget` `:4949`, `ShowVerticalTabPanelInRestoredWindowsWidget` `:4994`,
`HideTitleBarSearchBarInVerticalTabsWidget` `:5044`, `EditToolbarWidget` `:5147`,
`DirectoryTabColorsWidget` `:5245`; `UseLatestUserPromptAsConversationTitleInTabNamesWidget` `:5094`
**ocultar** — INCERTO/IA), Painéis (`DimInactivePanesWidget` `:3923`, `FocusFollowsMouseWidget`
`:3966`), Painel de ferramentas (`ToolsPanelStateScopeWidget` `:3526`, `ToolsPanelProjectExplorerWidget`
`:3576`, `ToolsPanelGlobalSearchWidget` `:3662`), Projetos (**CRIAR** `LocalWorkspaceTabsInSidebarWidget`
para `appearance.local_workspace.tabs_in_sidebar`, `app/src/workspace/tab_settings.rs:509-517`, com
par de paleta + context flag nova `LOCAL_WORKSPACE_TABS_IN_SIDEBAR_FLAG` em `sv/mod.rs` `pub mod flags`
inserida em `workspace/view.rs` junto de `:26779`).

**Notificações** — `FeaturesPageView`: `DesktopNotificationsWidget` `:5229` (esconder subopções de
agente Warp); **CRIAR** linha "Duração do aviso" para `notifications.toast_duration_secs`
(`app/src/terminal/session_settings.rs:427`).

**Sistema** — `FeaturesPageView`: `GPUWidget` `:7613`, `GraphicsBackendWidget` `:7760`,
`AsyncFindWidget` `:7830`, `MouseScrollMultiplierWidget` `:5040`; `LigaturesWidget`
(`appearance_page.rs:4638`, categoria própria "Desempenho" na view de Aparência); **CRIAR**
"Verbosidade de acessibilidade" (`accessibility.accessibility_verbosity`,
`app/src/settings/accessibility.rs:14`).

**Terminal** — `FeaturesPageView` + `WarpifyPageView`: Sessão (`StartupShellWidget` `:5416`,
`WorkingDirectoryWidget` `:5455`, `BlockLimitWidget` `:5171`), Teclas (`ExtraMetaKeysWidget` `:5560`,
`CtrlTabBehaviorWidget` `:6911`), Mouse e área de transferência (`MouseReportingWidget` `:6955`,
`ScrollReportingWidget` `:7011`, `FocusReportingWidget` `:7069`, `CopyOnSelectWidget` `:7288`,
`Osc52ClipboardAccessWidget` `:7386`, `SmartSelectWidget` `:7163`), Sino (`AudibleBellWidget` `:7116`),
Blocos (`SnackbarHeaderWidget` `:4748`, `LinkTooltipWidget` `:4802`), Integração de shells
(`SubshellsWidget` `warpify_page.rs:541`, `SSHWidget` `:603`; `TitleWidget` `:486` some — o
cabeçalho é do host). Ocultar `ShowTerminalZeroStateBlockWidget` `:7293` (MORTO).

**Entrada e edição** — `AppearanceSettingsPageView` + `FeaturesPageView` (primeira seção que
compõe duas views): Entrada (`InputTypeWidget` `appearance_page.rs:3738` como seg, `PromptWidget`
`:3835`, `InputModeWidget` `:3802`), Edição (`AutocompleteSymbolsWidget` `features_page.rs:5782`,
`VimModeWidget` `:6299`), Completions e sugestões (`ErrorUnderliningWidget` `:5828`,
`SyntaxHighlightingWidget` `:5874`, `WarpCompletionsWidget` `:5970`, `NativeShellCompletionsWidget`
`:6052`, `CompletionsMenuWhileTypingWidget` `:5920`, `CommandCorrectionsWidget` `:6112`,
`AliasExpansionWidget` `:6158`, `AutosuggestionKeybindingHintWidget` `:6666`,
`AutosuggestionIgnoreButtonWidget` `:6721`, `TabKeyBehaviorWidget` `:6777`), Mouse
(`MiddleClickPasteWidget` `:6205`, `RightClickBehaviorWidget` `:6252`,
`PreserveInputFocusOnBlockSelectionWidget` `:6618`). Ocultar `AtContextMenuInTerminalModeWidget`
`:6410`, `SlashCommandsInTerminalModeWidget` `:6462`, `ShowTerminalInputMessageLineWidget` `:6570`
(MORTOS). `WorkflowsInCommandSearch` `:7509` (INCERTO) → ocultar até verificar.

**Editor de código** — `EditorAndCodeReviewPageView`: `ExternalEditorCodeWidget`
`code_editor_review_page.rs:343`, `CodeEditorLineNumberModeWidget` `:705`,
`ShowHiddenFilesToggleWidget` `:577`, `FormatOnSaveToggleWidget` `:619`, `AutoSaveToggleWidget`
`:662`, `CodeReviewPanelToggleWidget` `:409`, `CodeReviewDiffStatsToggleWidget` `:452`. Ocultar
`ProjectExplorerToggleWidget` `:494` e `GlobalSearchToggleWidget` `:537` (duplicam Abas e layout) e
`AutoOpenCodeReviewPaneCodeWidget` `:368` (depende do agente). Criar pares de paleta para format on
save e auto save.

**Projetos e organizações** — CRIAR (§4.3) + MOVER a lista LSP de `CodeIndexingPageView`
(`code_indexing_page.rs:150-470`) como categoria `.in_section(Projects)`; o bloco de indexação para
IA (`:765`) fica sem seção (oculto).

**Controle de versão** — CRIAR (§4.4).

**Navegador** — CRIAR (§4.2).

**Agentes** — CRIAR `AgentsPageView` (§4.1) + MOVER a categoria de `CLIAgentsPageView`
(`cli_agents_page.rs:127-135`) como "Agentes no terminal". `should_render` da página
(`cli_agents_page.rs:324-326`, hoje `AgentMode`) deixa de importar porque a seção é do host; os
widgets que dependem de IA (`CLIAgentCommandsWidget` `:664` se mapear para o agente Warp) ganham
`should_render` próprio.

**Privacidade e segurança** — `PrivacyPageView`: só `SecretRedactionWidget` `privacy_page.rs:648`
(categoria "Redação de segredos"; par de paleta para `hide_secrets_in_block_list`). Ocultar
`AppAnalyticsWidget` `:1382`, `CrashReportsWidget` `:1577`, `CloudConversationStorageWidget` `:1652`,
`NetworkLogWidget` `:1766`, `DataManagementWidget` `:1844`, `PrivacyPolicyWidget` `:1924`.

**Atalhos de teclado** — `KeybindingsView` reescrito (§5). **Sobre** — `AboutPageView` refeito (§4.5).

### 3.3 Slugs e compatibilidade

| Seção | `slug()` | `from_slug` também aceita |
|---|---|---|
| General | `General` | `Features` (página absorvida), `Account`, `Teams`, `Billing and usage`, `Referrals`, `Shared blocks`, `Warp Drive`/`WarpDrive`, `Environments`, `Oz Cloud API Keys`, `Warp Agent`/`Oz`/`AI`, `Profiles`, `Knowledge` (removidas → aterrissam em Geral) |
| TabsAndLayout | `Tabs and layout` | — |
| Notifications | `Notifications` | — |
| System | `System` | — |
| Terminal | `Terminal` | `Warpify` |
| InputAndEditing | `Input and editing` | — |
| EditorAndCodeReview | `Editor and Code Review` (inalterado) | `EditorAndCodeReview` |
| Projects | `Projects` | `Indexing and projects`, `CodeIndexing`, `Code` |
| SourceControl | `Source control` | — |
| Browser | `Browser` | — |
| Agents | `Agents` | `Third party CLI agents`, `ThirdPartyCLIAgents`, `MCP servers`, `MCP Servers`, `AgentMCPServers`, `Scripting` |
| Privacy, Appearance, Keybindings, About | inalterados | inalterados |

Enquanto as variantes legadas existirem (até a Fase 11), `slug()` delas continua igual para não
quebrar o teste `every_section_round_trips_through_its_slug` (`sv/mod_tests.rs:195`); `from_slug`
devolve a variante legada e `canonical()` resolve. Na Fase 11 o teste muda para "todo slug legado
resolve para uma seção navegável" (`from_slug_maps_superseded_page_names_to_the_page_that_replaced_them`,
`:296`, já é o padrão a seguir).

Bindings de paleta: manter nomes, trocar alvo/rótulo — `workspace:show_settings_features_page` →
General "Abrir configurações: Geral"; `..._warpify_page` → Terminal; `..._code_page` → Projects;
`..._privacy_page` → Privacy "Privacidade e segurança". Criar `workspace:show_settings_<slug>_page`
para Abas e layout, Notificações, Sistema, Terminal, Entrada e edição, Editor de código, Controle
de versão, Navegador, Agentes. Os de páginas mortas (`..._teams_page`, `..._billing_and_usage_page`,
`..._referrals_page`, `..._environments_page`, `show_ai_settings_page`, `..._shared_blocks_page`)
ganham `.with_enabled(|| !is_oss())` na Fase 2 e são removidos na Fase 11.

### 3.4 O que remover (Fase 11, depois que a nova IA estiver estável)

- Views e arquivos: `main_page.rs`, `billing_and_usage_*`, `teams_page*`, `referrals_page.rs`,
  `show_blocks_view.rs`, `warp_drive_page.rs`, `platform_page.rs`, `environments_page*`,
  `update_environment_form*`, `agent_assisted_environment_modal*`, `warp_agent_page.rs`,
  `agent_profiles_page.rs`, `knowledge_page.rs`, `mcp_servers_page.rs`, `custom_inference_modal*`,
  `custom_router_view.rs`, `execution_profile_view.rs`, `set_default_model_modal.rs`,
  `join_teams_modal.rs`, `transfer_ownership_confirmation_modal.rs`, `handoff_environment_creation_modal.rs`
  — **só se o fork abandonar oficialmente os canais não-OSS**. Senão, apenas excluir da nav OSS.
- Entradas de paleta órfãs (auditoria §6): fonte do agente (`appearance_page.rs:278`),
  telemetria/crash/conversas na nuvem (`privacy_page.rs:1985-2013`), toggles de agente/perfis/
  conhecimento/Drive, notificações de agente. Mecanismo: `ToggleSettingActionPair::is_supported_on_current_platform(false)`
  no OSS já na Fase 2; remoção física na 11.
- Variantes legadas de `SettingsSection`, `SettingsUmbrella` (vira `Group`), `canonical()` vira
  identidade e some.

---

## 4. Páginas novas

### 4.1 Agentes (artboard C2) — `sv/agents_page.rs`, `AgentsPageView`

Entregável já (sem depender do control plane):

| Bloco | Conteúdo | Fonte de dados |
|---|---|---|
| Cartão do servidor (`srow` 56, ponto + título 600 + help mono "kikito-browser mcp · stdio · um processo por agente" + tag) | Estado **derivado**: "Servidor MCP do Kikito pronto" (verde, só quando o binário existe **e** o control plane está disponível); hoje mostra "Servidor MCP indisponível neste Windows" + tag `warn` "Em breve" e help "Depende do control plane local no Windows". | `which kikito-browser` (PATH + pasta do app) e `local_control_publication_supported()` (`app/src/local_control/mod.rs:642-643`) |
| "Permitir agentes neste computador" (switch) | Liga `LocalControlMode` (`app/src/settings/local_control.rs:64-130`). No Windows fica **desabilitado** com help "Disponível quando o controle local funcionar no Windows". Par de paleta criado mas com `is_supported_on_current_platform(local_control_publication_supported())`. | idem |
| Cartões "Conectar um cliente" (grade 2 colunas, gap 12; `sbox` padding 14, gap 10; avatar 28 raio 6 n3 "CC"/"CX" 700 12) | Claude Code: `code_block("claude mcp add kikito -- kikito-browser mcp", 11)`, "Copiar comando" (primary) e "Adicionar ao .mcp.json" (outline). Codex: bloco TOML de 3 linhas, "Copiar configuração" e "Abrir config.toml". Tags: "Conectado"/"Configurado no projeto · .mcp.json" ou "Não configurado". **Nenhum token** no texto (o texto é constante). | Detecção só leitura: procurar `kikito` em `<projeto>/.mcp.json` e `~/.claude.json` (JSON) e em `~/.codex/config.toml` (`[mcp_servers.kikito]`, via crate `toml` já no workspace). Copiar via `ctx.clipboard()` + toast "Copiado". |
| "Adicionar ao .mcp.json" | Fase 7b: precisa do projeto ativo (vem do `WorkspaceModel`, `app/src/local_workspace/model.rs:468`) e de merge de JSON sem apagar chaves existentes; com backup `.mcp.json.bak`. Até lá, botão oculto. | — |
| "Abrir config.toml" | Abre `~/.codex/config.toml` no editor do Kikito (`SettingsAction::OpenCustomRouterFile`-like; reaproveitar o padrão de abrir arquivo do rodapé); se não existir, cria com o bloco após confirmação. | — |
| Conexões ativas | Depende do broker/leases (`agent-access-plan.md` Passo 0 e 4). Até lá: linha vazia "Nenhum agente conectado" (t-hint) e o bloco inteiro oculto se o control plane não estiver disponível. | futuro |
| "Agentes no terminal" | Categoria de `CLIAgentsPageView` hospedada; a linha principal = `CLIAgentWidget` (`cli_agents_page.rs:412`) com rótulo "Barra de ferramentas para Codex e Claude Code" e help "Aparece no terminal quando um desses agentes está rodando." Os demais widgets (rich input etc.) logo abaixo. | `agents.third_party.*` |
| Rodapé | `page_hint(shield, "Nenhum token entra no texto copiado. O agente herda o projeto e o terminal do processo que o abriu.")` | — |

Depende do control plane no Windows + binário `kikito-browser`: status "pronto", switch
funcional, "2 conectados", lista de conexões com "Revogar" e lease "Controlando". A página já
nasce com esses estados como enum (`AgentServerState { Unavailable { reason }, Ready { connected: usize } }`)
para trocar a fonte de dados depois sem mexer no layout. Testes: render-to-string dos textos
copiados (snapshot) e detecção de configuração com arquivos temporários.

### 4.2 Navegador — `sv/browser_page.rs`, `BrowserPageView`

Seguir os blocos de `docs/project-browser/ui-spec/07-config.md` com o vocabulário novo (`sbox`/`srow`,
não `.card`): cartão de runtime (WebView2: versão + "Copiar diagnóstico"), "Busca" (select do motor:
DuckDuckGo, Google, Bing — **criar** `BrowserSettings` com `define_settings_group!` no padrão de
`app/src/workspace/tab_settings.rs`, chave `browser.search_engine`, e trocar
`const SEARCH_ENGINE = "ddg"` em `app/src/browser/view.rs:49` por leitura do setting), "Dados do
navegador" (histórico com retenção, cookies, pasta de downloads — cada ação só quando o crate
`project_browser` expuser a operação; senão a linha mostra a tag "Em breve"), "Automação por
agentes" (mesmo switch master da página Agentes, um grupo de abas por terminal, arquivar abas ao
fechar — todos desabilitados até o control plane). Todos os toggles com par de paleta.

### 4.3 Projetos e organizações — `sv/projects_page.rs`, `ProjectsPageView`

- Organizações: lista em `sbox` (tile 28 com cor/inicial + nome + nº de projetos + botões naked
  "Renomear", "Cor", "Remover"). Lê `WorkspaceModel` (`SingletonEntity`, `model.rs:825`;
  `organizations()` `:229`, `projects_for_organization` `:250`) e **despacha `WorkspaceAction`
  existentes** para mutar (renomear/cor/remover já existem no menu de contexto), garantindo a
  persistência no SQLite que o workspace já faz. Reordenar por arrasto fica para depois.
- Projetos: por organização, nome + caminho mono 11 + status (`project_path_status` `:261`, tag
  warn "Pasta não encontrada") + "Abrir pasta" / "Remover".
- Pasta padrão para novos projetos: setting novo `local_workspace.default_project_dir` (select de
  pasta), usado por `create_dialog.rs`.
- Servidores de linguagem: categoria LSP movida de `code_indexing_page.rs:150-470`.

### 4.4 Controle de versão — `sv/source_control_page.rs`

Setting novo `SourceControlSettings` (`define_settings_group!`): `source_control.graph_current_branch_only`
(hoje `GitPanelState::graph_current_only` só em memória, `source_control/mod.rs:99-100`),
`source_control.remember_panel_layout` (persistir `GitPanelLayout` e recolhimentos
`:92-98`), `source_control.auto_fetch` + intervalo (futuro, linha com tag "Em breve"),
`source_control.git_path` (futuro). O painel passa a inicializar `GitPanelState` a partir desses
settings. Pares de paleta para os toggles.

### 4.5 Sobre (artboard C4) — `sv/about_page.rs` refeito

| Bloco | Implementação |
|---|---|
| Identidade: tile 56 raio 12 borda 2 amarelo "KT" 700 18 (ou o PNG atual `bundled/png/kikito-terminal-icon.png` recortado a 56) + título 20 + linha mono 12 t-sub `v{versão} · OSS · Windows x64 · {hash} · {data}` + "Copiar diagnóstico" outline | `BuildInfo { version, channel, os, arch, commit, date }` em `crates/warp_core/src/channel/state.rs` (ao lado de `app_version()`, `:335-349`), lendo `option_env!("GIT_RELEASE_TAG")`, `option_env!("KIKITO_GIT_COMMIT")`, `option_env!("KIKITO_BUILD_DATE")`. Placeholder `v#.##.###` (`about_page.rs:70`) vira `"desenvolvimento"`. |
| Versão real no bundle Windows | `script/windows/bundle.ps1:39-41`: quando `-RELEASE_TAG` vier vazio, derivar `$env:GIT_RELEASE_TAG = (git describe --tags --always --dirty)` e sempre exportar `$env:KIKITO_GIT_COMMIT = (git rev-parse --short HEAD)` e `$env:KIKITO_BUILD_DATE = (Get-Date -Format yyyy-MM-dd)`. `app/build.rs:116-121` já faz `rerun-if-env-changed=GIT_RELEASE_TAG`; acrescentar as duas novas. O Inno Setup já usa `GIT_RELEASE_TAG` (`bundle.ps1:365`), então o instalador passa a ter versão real. |
| Faixa "Esta versão não se atualiza sozinha…" + "Ver versões" | `Autoupdate` está off; botão abre `https://github.com/devjuanmarcos/kikito-warp/releases` (mesma URL base de `PRODUCT_SITE_URL`, `bundle.ps1:161`). |
| Diagnóstico (grade 2 colunas, gap 16) | Sistema (versão/build do Windows), Backend gráfico (`GPUSettings::preferred_backend` + adaptador efetivo), Motor do navegador (versão WebView2), Escala e zoom (DPI + `zoom_level`), Perfil de dados. "Copiar diagnóstico" copia essas linhas + caminhos em texto puro. |
| Pastas | settings.toml (`settings_file` path), `keybindings.yaml` (`keyboard::keybinding_file_path`, `app/src/keyboard.rs:97`), Logs (`warp-oss.log`), Dados locais (pasta do SQLite), Perfil do navegador. "Abrir" → `ctx.open_url(file://…)`/Explorer. |
| Licença e créditos | "Código aberto sob AGPL-3.0 e MIT" + "Código-fonte" (link do repositório na tag/commit da build — exigência da AGPL) + "Licenças" (abre `LICENSE-AGPL`/`LICENSE-MIT` embutidos); "Baseado no Warp — Denver Technologies, Inc." + "Componentes de terceiros" (gerar `THIRD_PARTY_LICENSES` com `cargo about` no bundle; enquanto não existir, o botão abre a pasta de licenças). |
| Links | "Relatar um problema" (issues), "Repositório", "Notas da versão" (release da tag) em acento 12, gap 16. |

Testes: `BuildInfo::summary_line()` e `diagnostics_text()` com valores fixos.

---

## 5. Atalhos de teclado (artboard C3)

Arquivos: `sv/keybindings.rs`, `app/src/keyboard.rs`, `crates/warpui_core/src/keymap.rs`,
`crates/warpui_core/src/keymap/context.rs`, `app/src/util/bindings.rs`, `app/src/workspace/mod.rs`.

1. **Filtrar por contexto/flags.** `EditableBindingLens.context` é privado (`keymap.rs:307-318`).
   Expor `pub fn context(&self) -> &ContextPredicate` e criar em `keymap/context.rs`
   `pub fn can_match_with(&self, unavailable: &dyn Fn(&str) -> bool) -> bool` (lógica de três
   valores: identificador indisponível = falso; demais = "talvez"; `Not(talvez)` = talvez). Em
   `KeybindingsView::on_page_selected` (`sv/keybindings.rs:750-802`) descartar bindings cujo
   predicado não pode casar com as flags mortas do canal (`IS_ANY_AI_ENABLED`, `ENABLE_WARP_DRIVE`,
   compartilhamento etc.; lista única `dead_context_flags()` ao lado de `app/src/features.rs:12-48`)
   e os slash commands de IA (`terminal/input.rs:2345-2377`) e de Drive. Testes em
   `context_tests.rs` (predicados com `!`, `&`, `|`).
2. **Grupos.** `BindingGroup` (`util/bindings.rs:798-828`) é esparso e não bate com o design.
   Criar `fn keybinding_category(name: &str, group: Option<&str>) -> KeybindingCategory` em
   `sv/keybindings_categories.rs` com tabela explícita: `Kikito` (ações de `WorkspaceAction` do
   workspace local: navegador, source control, nova aba no projeto, criar projeto/organização…),
   `Abas e painéis` (`workspace:*` de abas, `pane_group:*`), `Terminal` (`terminal:*`, `input:*`,
   `find:*`), `Navegador` (bindings novos), `Controle de versão` (git), `Editor` (`editor_view:*`,
   `editor:*`, `code_view:*`, `code_editor:*`, `file_tree:*`), `Geral` (resto). Teste: todo binding
   registrado cai numa categoria e nenhuma categoria do design fica vazia no OSS.
3. **Chips de filtro** (`filter_chip`): Todos, Kikito, Abas e painéis, Terminal, Navegador,
   Controle de versão, Editor, "Modificados N" (`original_trigger.is_some()`), "Conflitos N" (tom
   warn). Cabeçalho do grupo: `sgroup-title` + contador 11 t-hint ("ações novas, ainda sem tecla
   padrão" para Kikito).
4. **Linha** (`settings_row_compact`): rótulo 12; nota opcional 11 ("Alterado por você" t-sub;
   "Conflito com “X”" amarelo, fundo da linha amarelo 8 %); à direita `kbd_keys(.., Row)` ou
   "Definir" (naked) quando vazio; botão ícone "Restaurar padrão" quando modificado; gravação =
   campo 24 com borda acento "Pressione as teclas…". "Restaurar todos" (outline) no cabeçalho.
5. **Conflitos reais.** Trocar `ConflictMap` (`sv/keybindings.rs:105-145`) por um mapa
   `Keystroke → Vec<(name, context)>` que só acusa conflito quando os dois predicados podem casar
   ao mesmo tempo (`can_match_with` sobre `And(a, b)`) e que **inclui `FixedBinding`** (hoje
   ignorados). Corrigir os dois conflitos conhecidos: Ctrl+Shift+B (marcador × painel de abas
   verticais, `workspace/mod.rs:800`) → mover "Painel de abas verticais" para sem tecla padrão ou
   Ctrl+Shift+\\ (decidir); Ctrl+Shift+> (arquivos ocultos × IA, `terminal/view/init.rs:814-824`)
   some com o filtro do item 1. Teste: no OSS, `conflicts()` vazio com a tabela padrão.
6. **Perda de dados do `keybindings.yaml`.** `read_custom_keybindings` devolve `None` em YAML
   inválido (`app/src/keyboard.rs:128-139`) e `write_custom_keybinding`/`remove_custom_keybinding`
   fazem `unwrap_or_default()` e regravam só a entrada nova (`:64-75`, `:82-93`). Correção:
   `read_custom_keybindings() -> Result<Option<CustomKeybindings>, KeybindingsFileError>`; em erro
   de parse, **não gravar**: copiar o arquivo para `keybindings.yaml.bak-<timestamp>`, registrar
   aviso e devolver erro para a UI mostrar toast "keybindings.yaml tem erro; nada foi alterado.
   Abrir arquivo". Escrita atômica (arquivo temporário + `rename`) em `save_custom_keybindings`
   (`:100-120`). Testes com diretório temporário (o módulo já tem `cfg(test)` próprio, `:141+`;
   extrair a lógica pura para funções que recebem o caminho).
7. **Validação de teclas** (`KeystrokeDefined`, `sv/keybindings.rs:850-852` → `:703-728`):
   `fn validate_keystroke(k: &Keystroke) -> KeystrokeVerdict { Cancel, Reject(&'static str), Warn(&'static str), Accept }`:
   Esc = cancelar (hoje vira atalho, `:293-301`); tecla solta sem modificador (exceto F1–F24) =
   recusar; Ctrl+C/Ctrl+V/Ctrl+X/Ctrl+Z sozinhos = recusar no contexto de terminal ("reservado ao
   terminal"); Ctrl+Alt+letra = aviso AltGr (ABNT2); Alt+Space = aviso (menu do sistema). Testes
   unitários de tabela.
8. **Override por nome** (`update_binding_list`, `:934-947`, e `reset_keybinding_to_default`,
   `util/bindings.rs:515-530`): atualizar **todas** as linhas com o mesmo nome e mostrar a nota
   "Também muda: …" quando o nome é compartilhado por descrições diferentes.
9. **Bug de registro** `workspace:disable_terminal_input_syncing` (`app/src/workspace/sync_inputs.rs:14-21`,
   `with_custom_action` sem tecla) — verificar se deve ter tecla e alinhar.
10. **Ações Kikito sem atalho** (auditoria §3.4): registrar `EditableBinding` (sem tecla padrão)
    para `OpenLocalBrowser`, `ToggleLocalWorkspaceSourceControl`, nova aba no projeto, criar
    projeto/organização e as operações git de `WorkspaceAction` (`app/src/workspace/action.rs:147-244`),
    com descrições em PT. Navegador: "Focar barra de endereço" (Ctrl+L), "Recarregar página"
    (Ctrl+R) e "Assumir controle da aba" registrados no contexto do `BrowserView` (hoje não há
    nenhum binding em `app/src/browser/`).
11. Descrições ainda em inglês ("Toggle Files Palette", "Pin current tab", "Stop Synchronizing Any
    Panes" etc.): traduzir na mesma fase, por arquivo de registro.

---

## 6. Fases

Regra de cada fase: compila sozinha (`cargo check -p warp --bin warp-oss`), testes da fase com
`cargo nextest run -p <crate> <filtro>`, Clippy direcionado, `./script/format` no fim (ordem de
`AGENTS.md`). Nenhuma fase depende de outra que não esteja listada em "Depois de".

| Fase | Escopo | Arquivos (dono exclusivo) | Depois de | Testes | Gate visual |
|---|---|---|---|---|---|
| **F0 Primitivas** | `kt_style.rs` (tokens, switch/select/seg/tag/code/kbd/botões/chips/linhas/caixa), `Switch::with_track`, `UiBuilder::kikito_switch`, extração de `ghost_background`, ícone `Shield` | `sv/kt_style.rs` (novo), `crates/warpui_core/src/ui_components/switch.rs`, `crates/warp_core/src/ui/builder.rs`, `app/src/ui_components/kikito_style.rs` (novo), `ws_style.rs` (só reexport), `crates/warp_core/src/ui/icons.rs` + svg | — | `kt_style_tests.rs` (rótulos de tecla, cores derivadas), teste do switch (posição do polegar ligado/desligado) | nenhum (não aparece ainda) |
| **F1 Linha e caixa** | `build_toggle_element`, `render_body_item`, `render_dropdown_item`, `render_sub_header` → `settings_row`/`group_title`; categorias em `sbox` com divisórias; `PageType::render_section_body` + `match_data_for(section)` + `Category::in_section` (sem uso ainda) | `sv/settings_page.rs` | F0 | testes de `MatchData`/filtro por seção em `settings_page_tests.rs` (novo) | Aparência atual já com linhas 52/sbox (comparar uma `srow` com o C1) |
| **F2a Casca** | nav 232 com `Group`, ícones, badge, busca 28, rodapé; topbar "Configurações" + launcher; sidebar de projeto oculta; marcador do trilho | `sv/mod.rs` (render da nav), `sv/nav.rs`, `sv/settings_file_footer.rs`, `local_workspace/project_tabs.rs`, `local_workspace/mod.rs`, `org_rail.rs` | F0 (paralela a F1) | `nav` tests em `sv/mod_tests.rs` (`build_nav_stops` com grupos, `:341+`); `local_workspace/mod_tests.rs` (sidebar oculta com settings) | casca (nav + topbar) vs C1 com as 3 páginas atuais |
| **F2b Seções** | enum novo, default `General`, `canonical()`, slugs/`from_slug`, host de seção (`sv/section_host.rs`), fim do `retain`, roteamento da paleta por view de origem, `in_section` nas categorias de Features/Aparência/Warpify/Privacidade/Editor/Agentes de CLI/Indexação, bindings `show_settings_*`, deeplinks | `sv/mod.rs`, `sv/section_host.rs` (novo), `sv/mod_tests.rs`, `features_page.rs` (só `build_page` e `View::render`), `appearance_page.rs` (idem), `warpify_page.rs`, `privacy_page.rs`, `code_editor_review_page.rs`, `cli_agents_page.rs`, `code_indexing_page.rs`, `workspace/mod.rs` (bindings de settings), `uri/mod.rs`, `crates/integration/src/test/settings_navigation.rs` | F1, F2a | slugs (round-trip, legado → seção navegável, unicidade), "toda seção da nav OSS tem ≥1 widget visível", "toggle da paleta de Recursos chega à view" (unit em `mod_tests.rs` com `App::test`) | **Geral 1280×800 vs C1** (primeiro gate completo) |
| **F3 Geral/Terminal/Entrada/Notificações/Sistema** | textos de ajuda do design, `kikito_switch`, `apply_kikito_select_style`, seg da janela dedicada, divisão do `GlobalHotkeyWidget`, linhas novas (duração do toast, acessibilidade), ocultar mortos, pares de paleta faltantes (`snackbar`, `login_item`, `undo_close`, `async_find`, `osc52`, `new_tab_placement`) | `features_page.rs`, `warpify_page.rs`, `sv/mod.rs` só no bloco `pub mod flags` (+ `workspace/view.rs` contexto) | F2b | testes de paleta existentes; teste de `search_terms` em PT | Geral pixel a pixel vs C1; Terminal/Entrada seguem o mesmo vocabulário (checagem por medida) |
| **F4 Aparência/Abas e layout** | idem para `appearance_page.rs`; widget `tabs_in_sidebar` + par de paleta; remover "Crie seu próprio tema"; aviso de opacidade em PT; bug do ícone local-only do cursor (`:4728-4729`) | `appearance_page.rs`, `workspace/tab_settings.rs` (só se precisar de API), `workspace/view.rs` (contexto) | F2b (paralela a F3; conflito só no bloco `flags` — combinar ordem de merge) | `appearance_page_tests` existentes + par de paleta novo | checagem de medidas (sem artboard) |
| **F5 Atalhos** | §5 itens 1–11 | `sv/keybindings.rs`, `sv/keybindings_categories.rs` (novo), `app/src/keyboard.rs`, `crates/warpui_core/src/keymap.rs`, `keymap/context.rs`, `util/bindings.rs`, `workspace/mod.rs` (bindings Kikito e Ctrl+Shift+B), `workspace/sync_inputs.rs`, `browser/view.rs` (bindings) | F2b (por causa de `workspace/mod.rs`); paralela a F3/F4/F6/F7 | `context_tests.rs`, `keyboard` (YAML inválido não perde dados, escrita atômica), `validate_keystroke`, categorias, conflitos vazios no OSS | **Atalhos vs C3** |
| **F6 Sobre** | §4.5 | `sv/about_page.rs`, `crates/warp_core/src/channel/state.rs`, `script/windows/bundle.ps1`, `app/build.rs` | F2b; paralela a F3–F5, F7 | `BuildInfo` | **Sobre vs C4** (build com `bundle.ps1 -CHANNEL oss`) |
| **F7 Agentes (parte local)** | §4.1 sem control plane | `sv/agents_page.rs` (novo), `cli_agents_page.rs` (só rótulos/`should_render`), `SettingsPageViewHandle` em `sv/settings_page.rs` (+1 variante) | F2b | textos copiados (snapshot), detecção de config com temp dir | **Agentes vs C2** com o estado "indisponível"; estado "pronto" validado com dados falsos injetados no teste de render |
| **F8 Navegador** | §4.2 | `sv/browser_page.rs` (novo), `app/src/browser/settings.rs` (novo), `browser/view.rs:49` | F2b (e F5 se ambos tocarem `browser/view.rs` — fazer F8 depois de F5 ou dividir por função) | motor de busca → URL (já há testes em `project_browser::omnibox`) | medidas vs `ui-spec/07-config.md` adaptado |
| **F9 Projetos e organizações** | §4.3 | `sv/projects_page.rs` (novo), `code_indexing_page.rs` (categoria LSP), `local_workspace/create_dialog.rs` (pasta padrão) | F2b | lista a partir de `WorkspaceModel` de teste | medidas |
| **F10 Controle de versão** | §4.4 | `sv/source_control_page.rs` (novo), `app/src/workspace/view/local_workspace/source_control/settings.rs` (novo), `source_control/mod.rs` (inicialização do estado) | F2b | persistência dos toggles | medidas |
| **F7b/F8b Control plane** | status real, switch master, conexões/leases/Revogar, "Adicionar ao .mcp.json" | `sv/agents_page.rs`, `sv/browser_page.rs` | Passo 0 do `agent-access-plan.md` + binário `kikito-browser` | integração com o broker | C2 com dados reais |
| **F11 Limpeza** | remover páginas/variantes/entradas mortas, `canonical()`, `SettingsUmbrella`, slash commands e atalhos de IA/Drive | muitos (sequencial, por último) | todas | slugs legados ainda resolvem | regressão visual de todas as seções |

**Paralelismo**: depois de F0 → {F1, F2a} em paralelo → F2b (ponto único de integração em
`sv/mod.rs`) → {F3, F4, F5, F6, F7, F9, F10} em paralelo (donos de arquivo disjuntos; F3 e F4
mexem no bloco `flags` de `sv/mod.rs` e em `workspace/view.rs` — mesclar um de cada vez); F8 depois
de F5 (ou combinar a divisão de `browser/view.rs`). F11 por último.

### Gate visual (toda fase com artboard)

1. Renderizar o artboard: abrir `Config-<X>.dc.html` (depende de `support.js` na mesma pasta) no
   Chrome a 1280×800, DPR 1, e salvar PNG (ferramentas visuais do Chrome, conforme `AGENTS.md`).
2. Capturar o app: build OSS, janela redimensionada para 1280×800 de área cliente
   (`appearance.window.open_windows_at_custom_size` ou `SetWindowPos` via PowerShell), zoom 100 %,
   escala do Windows 100 %, tema escuro padrão, seção aberta por
   `warpctrl surface.settings.open --page <slug>` (ou paleta), screenshot da janela.
3. Comparar: sobreposição 50 % + diferença por pixel (ex.: Pillow `ImageChops.difference`) com
   tolerância ±1 px em posições e ΔE ≤ 3 em cores; ignorar a área dos três pontos do trilho e o
   texto variável (versão, hash, data, contagens).
4. Checklist de medidas obrigatórias por captura: nav 232; item 30 (ativo com borda fg3 e
   Semibold); grupo com padding 12/16/4; título 20/26; caixa raio 8; linha 52 com padding 10/14;
   switch 32×18 polegar 14 recuo 2; select 28; seg 22 dentro de 2; tag 18; kbd 16/20; código
   raio 6 padding 10/12; topbar 34; launcher 240×24.
5. Anexar as três imagens (artboard, app, diferença) em
   `docs/settings-redesign/evidence/<fase>/` e registrar os desvios aceitos (letter-spacing do
   overline, glifos de ícone diferentes dos SVG do canvas, fonte mono = fonte do terminal do
   usuário).

Seções sem artboard (Aparência, Abas e layout, Notificações, Sistema, Terminal, Entrada e edição,
Editor, Projetos, Controle de versão, Navegador, Privacidade) passam só pelo checklist de medidas
do item 4 — e vale pedir artboards ao design para Navegador e Projetos antes de F8/F9.
