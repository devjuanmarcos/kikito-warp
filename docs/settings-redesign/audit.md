# Auditoria da tela de Configurações — Kikito Terminal

Auditoria **somente leitura** (nenhum código alterado, cargo não executado). Base: árvore de trabalho em `main` em 2026-12-01. Caminhos relativos à raiz do repositório; `sv/` = `app/src/settings_view/`.

Premissas verificadas:

- O binário entregue é o canal **OSS** (`app/src/bin/oss.rs:10`, `script/windows/bundle.ps1:157-159` com `-CHANNEL oss`), em release, com as features `default` de `app/Cargo.toml`.
- Em OSS, `app/src/features.rs:12-48` força desligadas via `set_user_preference(false)`: `AgentMode`, `CloudObjects`, `CloudMode`, `McpServer`, sessões compartilhadas, `CloudEnvironments`, `Autoupdate`, `Changelog`, telemetria etc. Flags de UI como `AgentView`, `AgentManagementView`, `HOANotifications`, `AIRules` continuam **ligadas** (estão em `default`), o que vaza superfícies de IA mortas.
- `IsAnyAIEnabled` e `EnableWarpDrive` exigem login (`app/src/settings/ai.rs:2265-2274`, `app/src/drive/settings.rs:48-61`) → sempre falsos no fork.

---

## 1. Estrutura atual

### 1.1 Onde é montada

| Item | Evidência |
|---|---|
| Enum de seções `SettingsSection` (23 variantes) | `sv/mod.rs:312-339` |
| Rótulos PT exibidos (`Display`) | `sv/mod.rs:345-370` |
| Slugs estáveis (restore de sessão / `warpctrl surface.settings.open --page`) | `sv/mod.rs:386-412`, `from_slug` `:422-452` |
| Criação de todas as páginas (`settings_pages`) | `sv/mod.rs:~1300-1408` |
| **Filtro OSS: só 3 páginas sobrevivem** | `sv/mod.rs:1410-1420` (`is_local_build = channel == Oss`, `retain` Aparência/Atalhos/Sobre) |
| Navegação lateral OSS | `sv/mod.rs:1424-1429` |
| Navegação lateral do Warp completo (Conta, umbrella Agentes, Faturamento, umbrella Código, umbrella Cloud platform, Times, Aparência, Recursos, Atalhos, Warpify, Indicações, Blocos compartilhados, Drive, Privacidade, Sobre) | `sv/mod.rs:1430-1468` |
| Scripting inserido só com `WarpControlCli` (flag dogfood, fora de `default`) e nunca em OSS | `sv/mod.rs:1471-1481` |
| Página inicial OSS = Aparência | `sv/mod.rs:1484-1494` |
| Render da sidebar (páginas + umbrellas) | `sv/mod.rs:2530-2600` |
| Rodapé "Abrir arquivo de configurações" / alerta de erro do TOML (botão "Corrigir com agente de IA" só com IA ligada → oculto no fork) | `sv/mod.rs:2628-2643`, `sv/settings_file_footer.rs:100-140, 253-262` |
| Framework de página: `PageType::new_categorized` / `new_monolith`, `SettingsWidget` (render + `search_terms`) | `sv/settings_page.rs` |
| Busca de configurações filtra por `search_terms` de cada widget | `sv/mod.rs` (`pages_filter`, `update_filter`) |

### 1.2 O que o usuário vê hoje (OSS, Windows)

Ordem da navegação: **Aparência → Atalhos de teclado → Sobre o Kikito Terminal**. Nada mais.

Consequência central da auditoria: **cerca de 60 configurações locais e úteis existem no código, já traduzidas, mas estão invisíveis** porque moram em páginas removidas pelo `retain` (Recursos, Warpify, Privacidade, Editor e revisão de código, Agentes de CLI). Elas ainda funcionam via `settings.toml` e — curiosamente — via Command Palette, porque `sv/mod.rs:682-698` chama `init_actions_from_parent_view` de **todas** as páginas sem checar o canal.

---

## 2. Auditoria por seção e controle

Legenda: **FUNCIONA** (lido fora da página de settings, com evidência) · **MORTO** (nunca lido, ou depende de nuvem/login/IA da Warp) · **INCERTO**.

### 2.1 Aparência (`sv/appearance_page.rs`, `build_page` `:1355-1554`) — visível

| Categoria | Controle | Chave | Estado | Evidência |
|---|---|---|---|---|
| Temas | Link "Crie seu próprio tema" | — | **MORTO** (URL e callback `None` no OSS: parece link e não faz nada) | `appearance_page.rs:2834-2843` |
| Temas | Toggle "Sincronizar com o sistema" + cartões de tema claro/escuro | `ThemeSettings::use_system_theme`, temas | FUNCIONA | `:2964-3016`; cartão → `WorkspaceAction::ShowThemeChooser` `:2940` |
| Janela | Toggle "Abrir novas janelas com tamanho personalizado" + Colunas/Linhas | `appearance.window.open_windows_at_custom_size`, `new_windows_num_columns/rows` | FUNCIONA | `root_view.rs:1318, 1329` |
| Janela | Slider "Opacidade da janela" (+ aviso) | `appearance.window.override_opacity` | FUNCIONA (aviso termina em **inglês** e cita "Features > System", página inexistente no fork: `:3380-3383`) | `tab.rs:1240`, `workspace/util.rs:399` |
| Janela | Dropdown "Plano de fundo da janela" (Mica/Acrílico/Mica Alt) | `appearance.window.backdrop` (só Windows) | FUNCIONA | `root_view.rs:707, 774, 1304` |
| Janela | Dropdown "Ampliação" + reset | `appearance.window.zoom_level` | FUNCIONA | `lib.rs:1542` |
| Janela | Toggle "Visibilidade do painel de ferramentas igual em todas as abas" | `left_panel_visibility_across_tabs` | FUNCIONA | `workspace/view.rs:8802-8804, 7429` |
| Painel de ferramentas | Toggle "Explorador de projetos" | `code.editor.show_project_explorer` | FUNCIONA | `workspace/view.rs:27564, 31158` |
| Painel de ferramentas | Toggle "Busca global" | `code.editor.show_global_search` | FUNCIONA | `workspace/view.rs:27575` |
| Entrada | Rádio "Tipo de entrada" (Kikito Terminal / Shell PS1) | `terminal.input.input_box_type_setting` + `honor_ps1` | FUNCIONA | `settings/input.rs:236-268`, `terminal/input.rs:5295` |
| Entrada | Cartão de prompt (grid PS1 / chips de contexto, abre editor) | `honor_ps1`, chips | FUNCIONA; **INCERTO** quanto a chips de IA oferecidos no editor | `:3856-3916`, `context_chips/current_prompt.rs:1122` |
| Entrada | Dropdown "Posição da entrada" (inferior/superior/clássico) | `InputModeSettings::input_mode` | FUNCIONA | `terminal/input/agent.rs:93`, `terminal/find/model.rs:232` |
| Painéis | Toggle "Escurecer painéis inativos" | `appearance.panes.should_dim_inactive_panes` | FUNCIONA | `pane_group/pane/view/mod.rs:426` |
| Painéis | Toggle "O foco acompanha o cursor" | `appearance.panes.focus_pane_on_hover` | FUNCIONA | `pane_group/pane/mod.rs:552` |
| Blocos | Toggle "Modo compacto" | `appearance.spacing` | FUNCIONA | `terminal/settings.rs:221, 251` |
| Blocos | Toggle "Botão para ir ao fim do bloco" | `show_jump_to_bottom_of_block_button` | FUNCIONA | `terminal/view.rs:29385` |
| Blocos | Toggle "Divisórias entre blocos" | `appearance.blocks.show_block_dividers` | FUNCIONA | `terminal/input/terminal.rs:152` |
| Texto | Fonte do terminal: família, "ver todas as fontes", espessura, tamanho, altura de linha, restaurar | `appearance.text.font_name/font_size/font_weight/line_height_ratio` | FUNCIONA | `:4232-4473` |
| Texto | "Tamanho da fonte das anotações" (+ usar tamanho do terminal) | `notebook_font_size`, `match_notebook_to_monospace_font_size` | FUNCIONA só para notebooks/markdown locais; rótulo "anotações" enganoso | `notebooks/editor/mod.rs:206` |
| Texto | Dropdown "Manter contraste mínimo" | `appearance.text.enforce_minimum_contrast` | FUNCIONA | `terminal/alt_screen/alt_screen_element.rs:139` |
| Texto | Toggle "Ligaturas no terminal" | `ligature_rendering_enabled` | FUNCIONA | `terminal/ligature_settings.rs:20-25` |
| Cursor | Rádio "Formato do cursor" (vira texto com Vim ligado — mas o toggle de Vim está numa página oculta) | `appearance.cursor.cursor_display_type` | FUNCIONA | `editor/view/mod.rs:3124, 3503` |
| Cursor | Toggle "Cursor piscante" | `appearance.cursor.cursor_blink` | FUNCIONA | `editor/view/mod.rs:7596` |
| Abas | Toggle "Indicadores nas abas" | `appearance.tabs.show_indicators_button` | FUNCIONA | `tab.rs:1189` |
| Abas | Dropdown "Mostrar a barra de abas" | `workspace_decoration_visibility` | FUNCIONA | `workspace/view.rs:18075-18107` |
| Abas | Dropdown "Posição do botão de fechar aba" | `appearance.tabs.tab_close_button_position` | FUNCIONA | `workspace/view.rs:23680` |
| Abas | Toggle "Manter cor da aba ativa nas novas abas" | `preserve_active_tab_color` | FUNCIONA | `workspace/view.rs:16609` |
| Abas | Toggle "Usar abas verticais" | `appearance.vertical_tabs.enabled` | FUNCIONA | `workspace/header_toolbar_item.rs:64` |
| Abas | Toggle "Painel de abas verticais ao restaurar janelas" | `show_vertical_tab_panel_in_restored_windows` | FUNCIONA | `workspace/view.rs:7123` |
| Abas | Toggle "Ocultar busca da barra de título com abas verticais" | `hide_title_bar_search_bar_in_vertical_tabs` | FUNCIONA (**sem entrada na paleta**) | `workspace/view.rs:24803` |
| Abas | Toggle "Usar o último prompt como nome da aba" | `use_latest_user_prompt_as_conversation_title_in_tab_names` | **INCERTO** (ramo de conversa de IA morto; só sobra CLI agents de terceiros) | `terminal/view/pane_impl.rs:1160` |
| Abas | Editor "Organização da barra superior" (chips) | `appearance.tabs.header_toolbar_chip_selection` | FUNCIONA | `workspace/header_toolbar_editor.rs:89-99` |
| Abas | "Cores das abas por pasta" | `appearance.tabs.directory_tab_colors` | FUNCIONA | `workspace/view.rs:9249` |
| Tela cheia | Toggle "Espaçamento personalizado em tela alternativa" + px | `appearance.full_screen_apps.alt_screen_padding` | FUNCIONA | `terminal/view.rs:30032` |

Ocultos no Windows OSS (corretamente): ícone do app (`:1365`), desfoque (só macOS), "Conversas com agentes" (`:1427`), "Kikito Drive" (`:1433`), fonte do agente (`:1473`), traços finos (só macOS).

Bugs menores: `CursorTypeWidget` usa a storage key do *blink* no ícone "local-only" (`:4728-4729`); termos de busca em inglês e citando "warp drive" (`:3534, 3479, 4486, 3153, 3709`); rótulos divergentes entre Settings e paleta ("Escurecer" × "reduzir brilho", "Cursor piscante" × "piscar cursor").

**Placar Aparência:** 34 controles visíveis → 31 FUNCIONA, 1 MORTO, 2 INCERTO.

### 2.2 Atalhos de teclado (`sv/keybindings.rs`) — visível

Ver seção 3.

### 2.3 Sobre (`sv/about_page.rs`) — visível

Ver seção 4.

### 2.4 Páginas que existem no código mas estão ocultas no fork

| Página (arquivo) | Conteúdo | Veredito |
|---|---|---|
| **Recursos** (`sv/features_page.rs`, `build_page` `:2777-3107`) | Geral, Sessão, Teclas, Edição de texto, Entrada do terminal, Terminal, Notificações, Fluxos, Sistema | **~40 controles ÚTEIS + ~9 MORTOS** — já em PT. Ver tabela 2.5 |
| Warpify (`sv/warpify_page.rs:152-168`) | Subshells (lista/denylist), SSH (warpificação, denylist de hosts, reuse ControlMaster, wrapper legado) | ÚTIL (exceto `ssh_extension_install_mode`, gated por `SshRemoteServer`, `:660`; tmux wrapper só mac/linux) |
| Privacidade (`sv/privacy_page.rs:226-236`) | Redação de segredos (`privacy.secret_redaction.*`, regex custom) | ÚTIL; telemetria, crash reports, armazenamento de conversas na nuvem, apagar conta → MORTO |
| Editor e revisão de código (`sv/code_editor_review_page.rs:68-93`) | Editor externo, numeração de linhas, explorador, busca global, arquivos ocultos, format on save, auto save, botão/estatísticas de revisão | ÚTIL (exceto auto-abrir revisão na 1ª mudança do agente) |
| Indexação e projetos (`sv/code_indexing_page.rs`) | Indexação para IA (MORTO, `:765`) + **lista de workspaces com servidores LSP** (ligar, instalar, logs, `:150-470`) | Extrair a parte LSP |
| Agentes de CLI de terceiros (`sv/cli_agents_page.rs`) | Toolbar/composer para Claude Code, Codex, Gemini (`agents.third_party.*`) | ÚTIL, mas oculta duas vezes: `should_render = AgentMode` (`:324-326`). O footer já funciona sem IA (`terminal/view/use_agent_footer/mod.rs:335-346`) |
| Servidores MCP (`sv/mcp_servers_page.rs`) | MCPs **consumidos pelo agente da Warp** | MORTO (`McpServer` off, `sv/ai_shared.rs:35`). Não é a seção MCP que o dono pediu |
| Automação/Scripting (`sv/scripting_page.rs` + `app/src/settings/local_control.rs:64-130`) | Instala `warpctrl`, liga `LocalControlMode` (secure storage) | Inútil hoje no Windows: `local_control_publication_supported()` = `cfg!(not(target_os = "windows"))` (`app/src/local_control/mod.rs:642-643`). Pré-requisito do MCP do navegador |
| Conta, Faturamento, Times, Indicações, Blocos compartilhados, Drive, Cloud platform (Ambientes, Chaves de API), Agente de IA, Perfis, Conhecimento | Login/nuvem/IA Warp | MORTO — remover |

### 2.5 Recursos — controles úteis (para reaproveitar)

| Grupo | Controle | Chave | Estado | Evidência (`features_page.rs`) |
|---|---|---|---|---|
| Geral | Restaurar sessões | `general.restore_session` | FUNCIONA | `:4652` |
| Geral | Cabeçalho fixo do bloco | `general.snackbar_enabled` | FUNCIONA | `:4748` |
| Geral | Tooltip de links | `general.link_tooltip` | FUNCIONA | `:4802` |
| Geral | Aviso antes de sair | `general.show_warning_before_quitting` | FUNCIONA | `:4848` |
| Geral | Iniciar com o sistema | `general.login_item` (mac/win) | FUNCIONA | `:4895` |
| Geral | Multiplicador de rolagem | `general.mouse_scroll_multiplier` | FUNCIONA | `:5040` |
| Geral | Terminal padrão do sistema | ação | INCERTO | `:5124` |
| Geral | Busca assíncrona | `experimental.async_find_enabled` | FUNCIONA | `:7830` |
| Geral | Modo de sessão padrão / tab config | `general.default_session_mode` | MORTO (alterna agente) | `:7460` |
| Geral | Changelog após atualizar | `general.show_changelog_after_update` | MORTO | `:4993` |
| Sessão | Limite de linhas do bloco | `terminal.maximum_grid_size` | FUNCIONA | `:5171` |
| Sessão | Shell de inicialização | `session.startup_shell_override` | FUNCIONA | `:5416` |
| Sessão | Diretório de trabalho | `session.working_directory_config` | FUNCIONA | `:5455` |
| Sessão | Desfazer fechamento + período | `general.undo_close.*` | FUNCIONA | `:5493` |
| Sessão | Confirmar ao fechar sessão compartilhada | `general.should_confirm_close_session` | MORTO | `:5513` |
| Teclas | Alt como Meta (esq./dir.) | `terminal.input.extra_meta_keys` | FUNCIONA | `:5560` |
| Teclas | Comportamento do Ctrl+Tab | `keys.ctrl_tab_behavior_setting` | FUNCIONA | `:6911` |
| Teclas | Atalho global / janela dedicada (quake) | `global_hotkey.*` | FUNCIONA | `:5639` |
| Edição | Fechar símbolos automaticamente | `text_editing.autocomplete_symbols` | FUNCIONA | `:5782` |
| Edição | Modo Vim (+ clipboard, status bar) | `text_editing.vim_*` | FUNCIONA | `:6299` |
| Entrada | Sublinhar erros, realce de sintaxe | `terminal.input.error_underlining_enabled`, `syntax_highlighting` | FUNCIONA | `:5828, 5874` |
| Entrada | Completions (Warp/nativas/ao digitar) | `terminal.input.*completions*` | FUNCIONA | `:5920, 5970, 6052` |
| Entrada | Correções de comando, expansão de alias | `command_corrections`, `alias_expansion_enabled` | FUNCIONA | `:6112, 6158` |
| Entrada | Colar com botão do meio, clique direito | `middle_click_paste_enabled`, `right_click_behavior` | FUNCIONA | `:6205, 6252` |
| Entrada | Autossugestões (dica, ignorar, Tab) | `terminal.input.autosuggestions.*` | FUNCIONA | `:6666, 6721, 6777` |
| Entrada | Manter foco na entrada ao selecionar bloco | `general.preserve_input_focus_on_block_selection` | FUNCIONA | `:6618` |
| Entrada | Menu "@", slash commands no terminal, linha de mensagem, símbolos para "@" | vários | MORTO (IA) | `:6410, 6462, 6518, 6570` |
| Terminal | Mouse/scroll/focus reporting | `terminal.*_reporting_enabled` | FUNCIONA | `:6955, 7011, 7069` |
| Terminal | Sino audível | `terminal.use_audible_bell` | FUNCIONA | `:7116` |
| Terminal | Seleção inteligente | `terminal.smart_select.*` | FUNCIONA | `:7163` |
| Terminal | Copiar ao selecionar | `terminal.copy_on_select` | FUNCIONA | `:7288` |
| Terminal | Acesso OSC 52 ao clipboard | `terminal.osc52_clipboard_access` | FUNCIONA | `:7386` |
| Terminal | Posição da nova aba | `general.new_tab_placement` | FUNCIONA | `:7424` |
| Terminal | Bloco de boas-vindas | `terminal.show_terminal_zero_state_block` | MORTO | `:7293` |
| Notificações | Desktop: comandos demorados, som | `notifications.preferences` | FUNCIONA (Windows roteado em `f5da52d56`); subopções de agente MORTO | `:5229` |
| Fluxos | Workflows globais na busca | `workflows.show_global_workflows_in_universal_search` | INCERTO | `:7513` |
| Sistema | Preferir GPU integrada | `system.prefer_low_power_gpu` | FUNCIONA | `:7613` |
| Sistema | Backend gráfico (só Windows) | `system.preferred_graphics_backend` | FUNCIONA | `:7760` |

Settings só-TOML (sem UI nem no Warp completo), candidatas: `notifications.toast_duration_secs` (`terminal/session_settings.rs:427`), `session.new_session_shell_override` (`:315`), `appearance.blocks.should_show_ssh_block` (`settings/block_visibility.rs:34`), `accessibility.accessibility_verbosity` (`settings/accessibility.rs:14`), `terminal.input.classic_completions_mode` (`settings/input.rs:55`).

---

## 3. Atalhos de teclado

### 3.1 Como a página funciona

- Lista = `ctx.editable_bindings()` (`sv/keybindings.rs:750-802` → `crates/warpui_core/src/core/app.rs:1977` → `keymap.rs:441-447, 782-784`): **toda** `EditableBinding` com `enabled_predicate` verdadeiro. **Não filtra por contexto**, então atalhos presos a `IS_ANY_AI_ENABLED`, `ENABLE_WARP_DRIVE` ou compartilhamento aparecem e nunca disparam.
- `FixedBinding` nunca aparece (inclui os pares de toggles e Ctrl+Tab).
- Dedup por `(name, description)` (`keybindings.rs:761-784`); `group` não é usado → lista plana de ~330-380 linhas sem categorias.
- Tecla Windows: `with_mac_key_binding` é no-op fora do mac (`keymap.rs:688-697`); `with_linux_or_windows_key_binding` (`:701-713`); `cmd_or_ctrl_shift` → `ctrl-shift-X` (`util/bindings.rs:864`); `Trigger::Custom` resolvido em `util/bindings.rs:265-472` / `lib.rs:1330-1333`.
- Persistência: `keybindings.yaml` em `config_local_dir()` (`app/src/keyboard.rs:33, 64-97`).

### 3.2 Atalhos que aparecem e não fazem nada (Windows OSS)

| Ação | Atalho | Motivo | Evidência |
|---|---|---|---|
| Alternar assistente de IA (legado) | Ctrl+Space | habilitado por `!AgentMode`, contexto exige IA | `workspace/mod.rs:1362-1372` |
| Perguntar à IA (seleção / geral) | Ctrl+Shift+Space | idem | `terminal/view/init.rs:796-833` |
| Perguntar à IA sobre o último bloco | Ctrl+Shift+> | idem; **colide** com "Arquivos ocultos" | `init.rs:814-824` |
| Painel lateral: conversas / lista de conversas | Alt+2 / Ctrl+Shift+A | contexto IA | `workspace/mod.rs:809-817, 869-882` |
| Painel de gerenciamento de agentes | Ctrl+Shift+M | contexto IA | `workspace/mod.rs:1546-1555` |
| Modo de execução automática | Ctrl+Shift+I | contexto IA | `init.rs:988-996` |
| Fila do próximo prompt | Ctrl+Shift+J | contexto IA | `init.rs:997-1005` |
| Modo de entrada agente/terminal | Ctrl+I (ambos) | contexto IA | `init.rs:1196-1214` |
| Ciclar sessão de orquestração | Ctrl+Alt+] / [ | contexto IA (e Ctrl+Alt = AltGr no ABNT2) | `init.rs:1067-1090` |
| Sugestões de comandos de IA | Ctrl+` | contexto IA | `terminal/input.rs:2292-2304` |
| Aceitar sugestão de prompt | Alt+Shift+Enter | depende de IA | `init.rs:336-355` |
| /agent, /cloud-agent, /conversations, /open-repo | Ctrl+Shift+Enter, Ctrl+Alt+Enter, Ctrl+Shift+Y, Ctrl+Alt+O | slash commands de IA | `search/slash_command_menu/static_commands/bindings.rs:11-30` |
| ~55 "Slash command: /x" | (sem tecla) | registrados sem `with_enabled`; maioria IA/billing/MCP/nuvem | `terminal/input.rs:2345-2377` |
| Painel lateral: Warp Drive | Alt+4 | exige Drive | `workspace/mod.rs:836-844` |
| ~15 ações de Drive (notebooks, workflows, pastas, env vars, prompts, importar) | (sem tecla) | exigem Drive | `workspace/mod.rs:665-731, 1375-1465` |
| Modal de workflows do time | Ctrl+Shift+S | Drive; **colide** com "Salvar como" | `init.rs:444-454`, `code/view.rs:109-114` |
| Compartilhar bloco / parar compartilhamento | (sem tecla) | compartilhamento off | `init.rs:564-572, 947-956` |
| Desabilitar sincronia de entradas | (sem tecla) | **bug**: `with_custom_action` sobrescreve `with_key_binding` | `workspace/sync_inputs.rs:14-21` |
| Fechar janela, paleta de navegação, abrir atalhos, maximizar/redimensionar painel, copiar comando, menu de contexto do bloco… | (vazio) | só têm tecla no macOS | `util/bindings.rs:351-400`, `pane_group/mod.rs:419-453` |

Suspeitos (funcionam, mas o Windows/ABNT2 interfere): Ctrl+Alt+setas (rotação de tela de drivers Intel, `pane_group/mod.rs:377-411`); Ctrl+Shift+( e ) (layout de teclado, `workspace/mod.rs:1433-1448`); Ctrl+Shift++ e > (dependem do layout, `:779-835`); Alt+Space (menu de sistema, `editor/view/mod.rs:992-998`); `meta-*` do editor sem Alt-como-Meta.

Conflitos **reais**: Ctrl+Shift+B (marcador no bloco × painel de abas verticais, `workspace/mod.rs:800`) e Ctrl+Shift+> (arquivos ocultos × IA). Os demais avisos de conflito são falsos positivos porque `ConflictMap` ignora contexto (`keybindings.rs:106-145`).

### 3.3 Bugs de UX da página

1. Conflitos ignoram contexto e `FixedBinding` (falsos positivos e conflitos reais não detectados).
2. Aceita qualquer tecla (Ctrl+C, letra solta); Esc vira atalho em vez de cancelar (`keybindings.rs:293-301, 671-724`).
3. Override é por nome: mudar "Copiar comando e saída" muda "Copiar"; só a primeira linha é atualizada (`:934-947`).
4. "Restaurar padrão" pega a primeira variante do nome (`util/bindings.rs:520-523`).
5. **Perda de dados**: `keybindings.yaml` com YAML inválido é regravado só com a entrada nova (`keyboard.rs:71-74, 89-92, 128-139`).
6. Acordes aparecem truncados (`code/view.rs:121, 128`).
7. Descrições ainda em inglês ("Toggle Files Palette", "Pin current tab", "Import To Personal Drive"…).

### 3.4 Ações do Kikito sem atalho nem entrada na paleta

`WorkspaceAction` (`app/src/workspace/action.rs:147-244`): Source Control (`ToggleLocalWorkspaceSourceControl`), **navegador do projeto** (`OpenLocalBrowser`), novo terminal no projeto, atribuir aba ao projeto, Home/criar organização/criar projeto, selecionar/fechar/mover/renomear aba do projeto, menu de nova aba, e Git (stage all, unstage all, commit, commit all, amend, desfazer commit, menu de branch, criar branch, selecionar repositório). Única exceção: `workspace:toggle_local_workspace_tabs_in_sidebar`, registrado **sem tecla** (`workspace/mod.rs:324-331`).

**Placar Atalhos:** ~330-380 linhas exibidas; ~95-110 mortas (≈22 com tecla visível); ~120 sem tecla no Windows; 2 conflitos reais; 1 bug de registro; 7 bugs de UX; ~20 ações Kikito sem atalho.

---

## 4. Página "Sobre"

Hoje (`sv/about_page.rs:60-125`): ícone, "Kikito Terminal", versão e botão copiar versão. Só isso.

- A versão vem de `option_env!("GIT_RELEASE_TAG")` (`crates/warp_core/src/channel/state.rs:347-349`); sem ela mostra o placeholder **"v#.##.###"** (`about_page.rs:70`). `script/windows/bundle.ps1` não define `GIT_RELEASE_TAG` (só os scripts mac/linux) → no Windows a versão provavelmente aparece como placeholder.
- Copyright do bundle ainda é "Denver Technologies, Inc" (`app/src/bin/oss.rs`, plist; `LICENSE-AGPL`, `LICENSE-MIT`).

Falta:

- Versão real (tag/commit/data de build, canal, arquitetura) e botão "Copiar diagnóstico" (versão, SO, backend gráfico, runtime WebView2, caminhos).
- **Licença AGPL-3.0 + MIT e link para o código-fonte do fork** (a AGPL exige oferecer o fonte a quem usa o binário modificado), atribuição ao Warp (Denver Technologies) e licenças de terceiros (crates/WebView2).
- Atalhos para pastas: arquivo de configurações, `keybindings.yaml`, logs (`warp-oss.log`), dados/SQLite, perfil do navegador.
- Links: repositório, relatar problema, changelog local (a flag `Changelog` está desligada).
- Atualizações: não há autoupdate (`Autoupdate` off) — dizer isso explicitamente ou oferecer "verificar no GitHub".

---

## 5. O que deveria estar nas Configurações e não está

1. **Página Recursos inteira** (≈40 controles úteis, tabela 2.5), Warpify, Redação de segredos, Editor e revisão de código, LSP, Agentes de CLI — todos prontos, ocultos pelo `retain` (`sv/mod.rs:1410-1420`).
2. **Workspace local / organizações / projetos (Kikito)**:
   - `appearance.local_workspace.tabs_in_sidebar` (`workspace/tab_settings.rs:509-517`) só existe no menu de contexto e num binding sem tecla.
   - Organizações, projetos e abas vivem no SQLite (`crates/persistence/src/schema.rs:199-207`, `app/src/persistence/local_workspace.rs`) e não têm tela de gestão (renomear, reordenar, cor, remover, pasta padrão de novos projetos).
   - Larguras do rail/sidebar são constantes (`local_workspace/mod.rs:26-27`).
3. **Source control**: `GitPanelState` só em memória (`local_workspace/source_control/mod.rs:87-126`): grafo só da branch atual, seções recolhidas, tamanhos. Não há auto-fetch, intervalo nem caminho do git.
4. **Navegador embutido**: sem nenhum setting. Motor de busca fixo `const SEARCH_ENGINE = "ddg"` (`app/src/browser/view.rs:49`). O desenho `docs/project-browser/ui-spec/07-config.md` prevê página "Navegador": cartão de runtime WebView2 + "Copiar diagnóstico", dados globais (histórico com retenção, cookies, pasta de downloads), "Automação por agentes" (permitir agentes, um grupo de abas por terminal, arquivar abas ao fechar), clientes conectados com "Revogar".
5. **Scripting / controle local** (`app/src/settings/local_control.rs`): página oculta e não funciona no Windows (`local_control/mod.rs:642-643`). O plano `docs/project-browser/agent-access-plan.md` (Passo 0) exige transporte por named pipe no Windows antes de qualquer acesso de agente.
6. **Nova seção MCP do Kikito (Codex / Claude Code)**: não existe. Conteúdo conforme `agent-access-plan.md` §3 Passo 4:
   - Status do servidor `kikito-browser mcp` (stdio, um processo por agente; binário dedicado ainda a criar).
   - Master "Permitir agentes neste computador" (= Scripting; desligar revoga leases).
   - Botões "Copiar configuração para Claude Code" (`.mcp.json` / `claude mcp add`) e "Copiar configuração para Codex" (`~/.codex/config.toml`, `[mcp_servers.kikito-browser]`), e "Instalar skill `kikito-browser`".
   - Lista de clientes conectados (lease, abas controladas, Revogar) e nota "nenhum token entra no texto copiado".
   - Dependências abertas: control plane no Windows, binário `kikito-browser`, hipóteses de herança de ambiente.
7. **Agentes de CLI** (Claude Code/Codex toolbar e composer) devem ir para a mesma área de "Agentes", com `should_render` desacoplado de `AgentMode`.

---

## 6. Regra da Command Palette (todo toggle precisa de Ativar/Desativar)

Mecanismo: `ToggleSettingActionPair` + context flag em `sv/mod.rs:498+` (`pub mod flags`), registrado por `add_toggle_setting_action_pairs_as_bindings`.

Toggles **sem** entrada na paleta:

- Visível hoje: "Ocultar busca da barra de título com abas verticais" (`hide_title_bar_search_bar_in_vertical_tabs`) — nem context flag existe.
- Kikito: `appearance.local_workspace.tabs_in_sidebar` (só um toggle único, sem flag nem par).
- Locais que voltarão no redesign: `general.snackbar_enabled`, `general.login_item`, `general.undo_close.enabled`, `experimental.async_find_enabled`, `code.editor.format_on_save`, `code.editor.auto_save`, `agents.third_party.submit_on_ctrl_enter`, `warpify.ssh.enable_legacy_ssh_wrapper`, toggles de subshell, `privacy.secret_redaction.hide_secrets_in_block_list`. (Enums `osc52_clipboard_access` e `new_tab_placement` também sem entrada.)
- Novos a criar: todos os toggles das seções Navegador e MCP.

Entradas de paleta **órfãs** (registradas, mas mortas no fork): fonte do agente igual à do terminal (`appearance_page.rs:278`), notificações de agente/needs-attention/in-app, slash commands no terminal, menu "@", linha de mensagem, símbolos de codebase, telemetria, crash reporting, armazenamento de conversas na nuvem (`privacy_page.rs:1985-2013`), e toggles de warp_agent, perfis, conhecimento, Drive. Várias ainda em inglês.

---

## 7. Proposta de nova arquitetura de informação

Princípios: só o que funciona offline; agrupar por tarefa do usuário (não por herança do Warp); uma página por área, com categorias internas; busca global mantida; rodapé "Abrir arquivo de configurações" mantido.

| # | Seção nova | Conteúdo | Origem |
|---|---|---|---|
| 1 | **Geral** | Iniciar com o sistema, restaurar sessões, aviso ao sair, desfazer fechamento, posição da nova aba, atalho global/janela quake, terminal padrão | MOVER de Recursos |
| 2 | **Aparência** | Tema, fonte e texto, cursor, janela (opacidade, Mica, zoom, tamanho), blocos, tela cheia | MANTER (enxugar) |
| 3 | **Abas e layout** | Abas horizontais/verticais, barra de abas, botão fechar, cores por pasta, barra superior, painéis (escurecer, foco no hover), painel de ferramentas, **abas do projeto na sidebar** | MOVER de Aparência + CRIAR toggle Kikito |
| 4 | **Terminal** | Shell de inicialização, diretório inicial, limite de linhas, mouse/scroll/focus reporting, copiar ao selecionar, OSC 52, sino, seleção inteligente, rolagem, Alt como Meta, Ctrl+Tab | MOVER de Recursos |
| 5 | **Entrada e edição** | Tipo e posição da entrada, prompt, completions, autossugestões, correções, alias, realce, Vim, símbolos, colar/clique direito | MOVER (Aparência + Recursos) |
| 6 | **Projetos e organizações** | Lista/ordem/cor das organizações, projetos (pasta, remover), pasta padrão, LSP por workspace | CRIAR + MOVER LSP |
| 7 | **Controle de versão** | Grafo só da branch atual, persistir layout do painel, (futuro) auto-fetch, caminho do git | CRIAR |
| 8 | **Editor de código** | Editor externo, numeração, arquivos ocultos, format on save, auto save, revisão de diff | MOVER |
| 9 | **Navegador** | Runtime WebView2, motor de busca, histórico/cookies/downloads, automação por agentes, clientes conectados | CRIAR (spec 07) |
| 10 | **Agentes (Codex e Claude Code)** | Toolbar/composer de agentes de CLI, notificações de agentes externos, **MCP do Kikito** (status, permitir agentes, copiar config Claude/Codex, instalar skill, clientes/leases, revogar) | CRIAR + MOVER Agentes de CLI; absorve Scripting |
| 11 | **Notificações** | Desktop, comandos demorados, som, duração do toast | MOVER |
| 12 | **Privacidade e segurança** | Redação de segredos, regex custom | MOVER (só esse widget) |
| 13 | **Sistema** | GPU integrada, backend gráfico, ligaturas/desempenho, acessibilidade | MOVER |
| 14 | **Atalhos de teclado** | Agrupados por `group`, filtrados por contexto/flags, com ações Kikito | MANTER (reescrever filtro) |
| 15 | **Sobre** | Versão real, diagnóstico, licenças AGPL/MIT + fonte, créditos Warp, pastas, links | MANTER (refazer) |

**Remover** (código e entradas de paleta): Conta, Faturamento e uso, Times, Indicações, Blocos compartilhados, Drive, Cloud platform (Ambientes, Chaves de API), Agente de IA Warp, Perfis, Conhecimento, Servidores MCP do agente Warp, indexação para IA, telemetria/crash/conversas na nuvem, changelog, modo de sessão padrão, link "Crie seu próprio tema", ~55 slash commands e ~37 atalhos de IA/Drive/compartilhamento.

**Corrigir no caminho**: filtro de atalhos por contexto (`.with_enabled`), conflitos reais Ctrl+Shift+B e Ctrl+Shift+>, bug de `sync_inputs.rs`, perda de dados em `keybindings.yaml`, validação de teclas, aviso de opacidade em inglês, `GIT_RELEASE_TAG` no bundle Windows, rótulos divergentes Settings × paleta, pares de paleta para todos os toggles.
