# 05 · Navegador + terminal + agente

Artboard `Navegador-Agentes.dc.html`, 1280×800. Shell e tokens: ver [README](README.md). **[H]** herdado, **[P]** proposta.

## Estrutura

Coluna principal: topbar 34 → linha `grow` (`align-items:stretch`) com terminal 440 à esquerda e navegador `grow` à direita. Dentro do navegador: grupos 30 → abas 34 → endereço 40 → banner 32 → página (grow). Chrome do navegador: 30 + 34 + 40 + 32 = 136. Sobreposto: menu "Visão do projeto".

## Trilho/sidebar (variações)

- Tile "P": inclui `.dot` accent (8×8, circular) em `right:-2; top:-2` indicando agente ativo **[P]**.
- Linha `fixture` ativa: ícone de agente 12 accent + contador "5" **[P]**; `admin-panel` contador "2".

## Topbar do projeto

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte | Origem |
|---|---|---|---|---|---|---|---|---|---|
| `.ptab.active` "codex · api" | 26 | 132 | 0 24 0 10 | 6 | 4 | 1px fg4 | fundo fg2, texto t-main; ícone agente accent 12 | 12px | H (aba de terminal) + ícone P |
| `.ptab` "Navegador" | 26 | 132 | 0 24 0 10 | 6 | 4 | 1px **fg3** (inline) | fundo **fg1** (inline), texto t-sub | 12px | P (estado "inativa com fundo" próprio) |
| Nova aba, launcher 240, controle de versão, configurações | idem 04 | | | | | | | | H |

## Terminal **[H]** (`.term`)

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Container `.term.col` | 100% | 440 (flex none) | 12 16 | 0 | — | direita 1px **split** | fundo bg, texto t-main | Hack 13px/18px |
| Prompt | 18 | — | — | — | — | — | `PS D:\fixture>` em `--green` (status); comando em t-main | mono 13/18 |
| Linha "● Validar o painel em localhost:3000" | — | — | margem-topo 8 | — | — | — | t-main | 13/18 |
| Comandos `$ kikito-play …` | — | — | margem-topo 8 | — | — | — | t-hint | mono 13/18 |
| Saídas (aba t_7f2, refs, clique) | — | — | — | — | — | — | t-sub | 13/18 |
| Linha do cursor | — | — | margem-topo 8; gap 2 | 2 | — | — | prompt `--green` | mono 13/18 |
| Cursor | 16 | 8 | margem-esquerda 4 | — | — | — | fundo accent | — |

Textos literais do terminal: `PS D:\fixture> codex`; "● Validar o painel em localhost:3000"; `$ kikito-play tab-new http://localhost:3000`; "aba t_7f2 · grupo codex·api · lease ativo"; `$ kikito-play snapshot`; `- heading "Painel" [ref=e3]`; `- button "Salvar" [ref=e12]`; `$ kikito-play click e12`; "clicou em “Salvar” · aguardando próxima instrução".

## Barra de grupos **[P]**

Mesmas medidas de 04 (altura 30, padding 0 8, gap 6, `.gchip` 22). Variação: ativo é "Codex · api 2"; "Manual 3" inativo; sem "Arquivados" e sem texto de perfil global. À direita: "Visão do projeto" `.btn.sm.naked.on` (fundo fg2, menu aberto) com chevron-down 12, 500 11px.

## Abas do navegador **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor |
|---|---|---|---|---|---|---|---|
| `.btab.active` "Painel · localhost" | 26 | 170 | 0 24 0 10 | 6 | 4 | 1px fg4 | fundo fg2, ícone agente em accent |
| `.btab` "Admin" | 26 | 130 | idem | 6 | 4 | transparent | t-sub, ícone agente em accent |
| Nova aba do navegador | 24 | 24 | 0 | — | 4 | — | **disabled** (opacidade .4) |

## Endereço **[P]**

Mesmas medidas de 04 (altura 40, botões 28×28, `.omni` 28 / raio 14 com `margin-left:4`). Diferenças: omnibox **sem** `.focus` (borda outline) e **sem** zoom; sem espaçadores de 4 ao redor do menu. Avançar `disabled`.

## Banner de lease **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.banner` | 32 | 100% | 0 12 | 10 | — | inferior 1px **accent** (override) | fundo acc2 | 12px |
| Ícone de agente | 14 | 14 | — | — | — | — | currentColor | `.ic.s` |
| Texto | — | grow | — | — | — | — | t-main; "Codex" 600 | 12px, ellipsis |
| Botão "Assumir controle" (`.btn.sm.outline`) | 24 | auto | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |

Texto literal: "**Codex** controla esta aba · terminal “codex · api”" / botão "Assumir controle".

## Página **[P]**

`.page` (#fff, hex fixo), padding 24, gap 14, coluna. Placeholders: título 20×150 (#d8dbe0, raio 3); grade 2 colunas gap 12 com cartões altura 72 (#eef0f3, raio 8); bloco altura 120; alvo do agente: botão 32×88 (#2f6fed, raio 4) com `outline:2px solid #19AAD8; outline-offset:2px` (hex fixo, conteúdo da página). Legenda "alvo atual do agente (ref e12)" Roboto 11px/16px #8a8f98, gap 8.

## Menu "Visão do projeto" (aberto) **[P]**

`.menu` em `right:16; top:66`, largura **320**, padding **6 0** (override de 9 0), fundo n2, borda 1px outline, raio 5, sombra padrão.

| Linha | Direita | Estado |
|---|---|---|
| `.mhead` "Visão do projeto · fixture" | — | cabeçalho (10/12 caixa alta, t-hint) |
| Manual (ícone pessoa) | "3 abas" (t-hint) | normal |
| Codex · pwsh api (ícone agente) | "2 abas · controlando" (t-main, sem hint) | **hover** (`.mi.hov`, accent) |
| Claude · pwsh web | "1 aba · ocioso" (t-hint) | normal |
| `.msep` | | |
| `.mhead` "Arquivados" | | |
| Codex · pwsh antigo (ícone terminal) | "4 abas" (t-hint) | normal |
| `.msep` | | |
| Novo grupo manual (ícone +) | — | normal |

## Estados registrados

- Agente controlando: banner accent + ícones de agente accent (trilho, sidebar, ptab, btab).
- Ativo: `.ptab.active`, `.gchip.active`, `.btab.active`; hover: `.mi.hov`; desabilitado: Avançar, Nova aba do navegador; menu aberto: `.btn.on`.
- Não especificados: banner no modo "humano assumiu" (existe a classe `.lease.human` no CSS mas nenhum uso neste artboard), erro de agente (ver 06).

## Divergências e ambiguidades

1. Aba "Navegador" do topbar usa overrides inline (`background:var(--fg1); border-color:var(--fg3)`) que não existem como classe; estado "aba com conteúdo agente-controlado mas inativa" não é descrito no CSS.
2. Menu "Visão do projeto" está em `top:66`, mas o botão que o abre está em y = 34 (topbar) + 15 (centro da barra de grupos) ≈ 49–64; alinhamento exato não é derivável.
3. Terminal: `.mono` redundante porque `.term` já define mono; prompt usa `--green` (status) para texto de prompt, tratado como status.
4. Texto "Codex · pwsh api" (grupo, menu) vs "codex · api" (ptab) vs "Codex · api" (chip, banner usa “codex · api” em aspas): três grafias do mesmo terminal.
5. Aba do navegador "Painel · localhost" (sem :3000) aqui vs "Painel · localhost:3000" em 04/08/09/10.
6. Botão "Nova aba do navegador" desabilitado sem explicação visual (provável: lease bloqueia abas novas).
7. Terminal 440 é fixo; não há regra de redimensionamento ou divisor arrastável (borda `--split`, 1px).
