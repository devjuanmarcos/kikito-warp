# 04 · Navegador — grupo manual

Artboard `Navegador-Manual.dc.html`, 1280×800, `is_interactive:false`. Shell, tokens e componentes base: ver [README](README.md). Aqui só o que é específico. **[H]** herdado, **[P]** proposta.

## Estrutura vertical da coluna principal

topbar 34 → barra de grupos 30 → abas 34 → endereço 40 → página (grow). Soma do chrome do navegador: 30 + 34 + 40 = 104 (+34 da topbar do projeto).

## Topbar do projeto (variação de 04)

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte | Origem |
|---|---|---|---|---|---|---|---|---|---|
| `.ptab` "pwsh · api" (inativa) | 26 | 120 | 0 24 0 10 | 6 | 4 | 1px transparent | texto t-sub | 12px | H |
| `.ptab.active` "Navegador" | 26 | 132 | idem | 6 | 4 | 1px fg4 | fundo fg2, texto t-main | 12px | P (aba de tipo navegador, ícone globo 12) |
| Botão "Nova aba" | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 | H |
| Launcher "fixture · parity" | 24 | 240 | 0 10 | 8 | 4 | 1px outline | fundo bg, t-hint | 12px | H |
| Controle de versão, Configurações | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 | H |

## Sidebar (variação)

Contador de "Projetos" = 2. Linha `fixture` ativa mostra ícone de agente 12 em accent (`aria-label` "Agente ativo") + contador "5"; `admin-panel` inativa, contador "2". Origem: ícone de agente **[P]**, restante **[H]**.

## Barra de grupos **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Barra | 30 | 100% | 0 8 | 6 | — | inferior 1px outline | fundo n1 | — |
| `.gchip.active` "Manual 3" | 22 | auto | 0 8 | 6 | 11 | 1px fg4 | fundo fg2, texto t-main; contagem t-hint | 11px |
| `.gchip` "Codex · pwsh api 2" | 22 | auto | 0 8 | 6 | 11 | 1px outline | texto t-sub; ícone de agente em accent; contagem t-hint | 11px |
| `.gchip` "Arquivados 4" | 22 | auto | 0 8 | 6 | 11 | 1px **tracejada** outline | texto t-sub | 11px |
| Espaçador | — | grow | — | — | — | — | — | — |
| "Perfil global compartilhado" | — | auto | — | 6 | — | — | t-hint; ícone globo 12 | 11px |
| Botão "Visão do projeto" (`.btn.sm.naked`) | 24 | auto | 0 8 | 6 | 4 | — | t-main | 500 11px |

Ícones dos chips: 12 (`.ic.xs`).

## Barra de abas do navegador **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Barra | 34 | 100% | 0 8 | 4 | — | inferior 1px outline | fundo n1 | — |
| `.btab.active` "Painel · localhost:3000" | 26 | 180 | 0 24 0 10 | 6 | 4 | 1px fg4 | fundo fg2, texto t-main | 12px, ellipsis |
| `.btab` "Docs da API" | 26 | 160 | idem | 6 | 4 | 1px transparent | t-sub | 12px |
| `.btab` "Entrar · provedor" | 26 | 160 | idem | 6 | 4 | 1px transparent | t-sub | 12px |
| Botão "Nova aba do navegador" | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 |
| Botão fechar `.x` (somente ativa) | 12 | 12 | — | — | — | — | — | absolute right 4, top 6 |

Ícones: globo completo na aba ativa, globo simplificado (círculo + linha) nas demais, 12.

## Barra de endereço **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Barra | 40 | 100% | 0 8 | 4 | — | inferior 1px outline | fundo n1 | — |
| Voltar | 28 | 28 | 0 | — | 4 | — | naked, t-main | ícone 16 |
| Avançar | 28 | 28 | 0 | — | 4 | — | **disabled** (opacidade .4) | ícone 16 |
| Recarregar | 28 | 28 | 0 | — | 4 | — | naked | ícone 16 |
| Espaçador | — | 4 | — | — | — | — | — | — |
| `.omni.focus` | 28 | grow | 0 10 | 8 | 14 | 1px accent (foco) | fundo bg | 12px |
| Cadeado | 14 | 14 | — | — | — | — | currentColor | `.ic.s` |
| URL | — | grow | — | — | — | — | `http://` e `/painel` em t-hint; `localhost:3000` em t-main | 12px, ellipsis |
| Zoom "100%" | — | auto | — | — | — | — | t-hint | 11px |
| Espaçador | — | 4 | — | — | — | — | — | — |
| Menu do navegador (`.on`) | 28 | 28 | 0 | — | 4 | — | fundo fg2 (aberto) | ícone 16 (três pontos) |

## Página (WebView2) **[P]**

Fundo `.page` #fff, texto #1b1b1b (conteúdo da página, hex fixo). Placeholders em hex fixo, fora do tema: sidebar da página 200 de largura (#f2f3f5, padding 20, gap 12), barras #d8dbe0/#e1e3e7 (raio 3), cartões #eef0f3 (raio 8, altura 96, grade 3 colunas gap 16), bloco #eef0f3 altura 200, painel principal padding 32 gap 20. Legenda: Roboto 11px/16px cor #8a8f98.

## Menu do navegador (aberto) **[P]**

Posição absolute `right:12; top:156`; largura 232 (override do 186), padding 9 0, fundo n2, borda 1px outline, raio 5, sombra `0 8px 24px rgba(0,0,0,.4)`. Itens `.mi` (padding 5 14, gap 8, 12px, ícone 14); separadores `.msep` (1px, margem 4 0).

| Item | Atalho/direita | Estado |
|---|---|---|
| Nova aba | `Ctrl T` (kbd, fundo rgba(0,0,0,.2), texto herdado) | **hover** (`.mi.hov`: fundo accent, texto #031318) |
| Restaurar aba fechada | `Ctrl ⇧ T` (kbd padrão) | normal |
| — separador — | | |
| Histórico | — | normal |
| Downloads | — | normal |
| Buscar na página | `Ctrl F` | normal |
| Zoom | "100%" em t-hint | normal |
| — separador — | | |
| Ferramentas do desenvolvedor | — | normal |
| Abrir no navegador externo | — | normal |
| Mover para grupo | chevron 12 à direita (submenu) | normal |
| — separador — | | |
| Configurações do navegador | — | normal |

## Tooltip **[P]**

`.tip` em `left:432; top:178`: "Recarregar" + kbd "Ctrl R". Padding 4 8, gap 6, raio 4, fundo n3, borda 1px outline, 11px.

## Textos literais

Grupos: "Manual", "Codex · pwsh api", "Arquivados", "Perfil global compartilhado", "Visão do projeto". Abas: "Painel · localhost:3000", "Docs da API", "Entrar · provedor". Aria: "Voltar", "Avançar", "Recarregar", "Menu do navegador", "Nova aba do navegador". Rodapé da página (legenda): "Conteúdo renderizado pelo WebView2 — fora do tema Kikito. O retângulo nativo fica abaixo das superfícies WarpUI (menus e diálogos passam por cima)."

## Estados registrados

- Hover: `.btn.naked:hover` (fg2); item de menu `.mi.hov` (accent).
- Ativo: `.ptab.active`, `.gchip.active`, `.btab.active`, `.btn.on` (menu aberto).
- Foco: `.omni.focus` (borda accent).
- Desabilitado: Avançar (`disabled`, opacidade .4).
- Pendente de especificação: hover/foco de `.btab` inativa, `.gchip`, estado de carregamento da aba (favicon/spinner), aba fixada.

## Divergências e ambiguidades

1. `canvas.json` lista 04 como 1280×800, mas o topo mostra "Controle de versão" na topbar; 08/09/10 omitem. Provável corte intencional, não declarado.
2. Menu do navegador usa largura 232, enquanto `.menu` base é 186 (override inline). Posição `top:156` assume 34 + 30 + 34 + 40 = 138 mais 18 de folga; não está alinhada ao botão (fim da barra em 138).
3. Item "Nova aba" mostra kbd com `background:rgba(0,0,0,.2)` (hex/rgba fixo) em vez de token, por estar sobre accent.
4. Aba "Navegador" no topbar é `.ptab.active`, mas o conteúdo exibe uma segunda camada de abas (`.btab`); a relação "uma ptab → N btabs" é implícita.
5. Zoom aparece em dois lugares (omnibox "100%" e item de menu "Zoom 100%"); comportamento do clique na omnibox não está definido.
6. Ícone `Ctrl ⇧ T` usa o símbolo ⇧, enquanto o baseline 03 usa "Shift" por extenso ("Ctrl Shift T"). Inconsistência de grafia.
