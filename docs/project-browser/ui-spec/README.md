# UI spec do navegador do Kikito Terminal

Medidas extraídas dos artboards HTML do design (`kikito.css` + `Navegador-*.dc.html`). Valores copiados do CSS/HTML, sem estimativa. Tema escuro é o padrão; o claro só redefine os tokens.

Fonte (somente leitura): `scratchpad/kt/project/` (`kikito.css`, `Main`, `Componentes`, `Workspace-Atual`, `Navegador-*.dc.html`, `canvas.json`).

## Índice

| Doc | Artboard | Canvas | Conteúdo |
|---|---|---|---|
| [04-manual.md](04-manual.md) | Navegador-Manual | 1280×800 | grupos, abas, endereço, menu do navegador, tooltip |
| [05-agentes.md](05-agentes.md) | Navegador-Agentes | 1280×800 | terminal ao lado, banner de lease, Visão do projeto |
| [06-estados.md](06-estados.md) | Navegador-Estados | 1440×960 | 9 cartões de estado vazio/carregando/erro |
| [07-config.md](07-config.md) | Navegador-Config | 1280×800 | Settings › Navegador |
| [08-responsivo.md](08-responsivo.md) | Navegador-Responsivo | 1280×800 | barra do dispositivo, breakpoints, palco |
| [09-inspecionar.md](09-inspecionar.md) | Navegador-Inspecionar | 1280×800 | destaque do alvo, painel de inspeção de 420 |
| [10-capture.md](10-capture.md) | Navegador-Capture | 1280×800 | seleção, popover, toast de confirmação |

Os artboards 01 (Main), 02 (Componentes) e 03 (Workspace-Atual) são baseline herdado; só o necessário para distinguir herdado de proposta está registrado aqui.

## Convenções dos docs

- Colunas: elemento | altura | largura | padding | gap | raio | borda | cor | fonte/tamanho/peso. Célula vazia ou `—` = não definido no HTML (herda ou é flex).
- `grow` = `flex:1 1 0; min-width:0`. `auto` = dimensionado pelo conteúdo.
- Cor sempre por token. Hex fixo só aparece quando o HTML também usa hex (status ou conteúdo da página) e vem marcado como "hex fixo".
- Origem: **[H]** herdado do workspace atual (existe em `Workspace-Atual.dc.html` ou no CSS base do chrome); **[P]** proposta nova do navegador (classes marcadas "navegador (proposta)" em `kikito.css`, ou elementos que só existem nos artboards 04–10).
- Fonte base do `.kt`: Roboto 400 12px/16px (`--sans`). Mono: Hack, "Roboto Mono". Pesos usados: 400, 500, 600, 700.

## Tokens (kikito.css)

| Token | Escuro | Claro |
|---|---|---|
| `--bg` | #050505 | #fff |
| `--fg` / `--fgrgb` | #fff / 255,255,255 | #111 / 17,17,17 |
| `--accent` | #19AAD8 | #00C2FF |
| `--accent-b` | #19AAD8 | #008EC4 |
| `--n1` / `--n2` / `--n3` / `--n4` | #121212 / #1E1E1E / #2B2B2B / #373737 | #F3F3F3 / #E7E7E7 / #DBDBDB / #CFCFCF |
| `--t-main` / `--t-sub` / `--t-hint` | foreground 90% / 60% / 40% | idem (com `--fgrgb` claro) |
| `--outline` / `--split` | foreground 10% / 15% | idem |
| `--fg1` / `--fg2` / `--fg3` / `--fg4` | foreground 5% / 10% / 15% / 20% | idem |
| `--acc2` | rgba(25,170,216,.25) (accent 25%) | rgba(0,194,255,.25) |
| status (hex fixo) | `--warn` #C28000, `--err` #BC362A, `--yellow` #E5A01A, `--green` #1CA05A, `--ok` #008E41 | idem |

Classes `.kt` com hex fixo no CSS (não tokenizadas): texto sobre accent `#031318` (`.btn.primary`, `.mi.hov`, pill ligado), `.btn.danger` e `.mi.danger` `#F0705F`, `.lease.human` fundo `rgba(229,160,26,.18)` + borda `--yellow`, `.page` fundo `#fff` texto `#1b1b1b`, sombra de menu/dialog/toast `0 8px 24px rgba(0,0,0,.4)`.

## Componentes base reutilizados (CSS)

| Componente | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.btn` | 32 | auto | 0 12 | 6 | 4 | 1px transparent | fundo transparent, texto t-main | 500 14px/16px |
| `.btn.sm` | 24 | auto | 0 8 | 6 | 4 | 1px | idem | 500 12px/16px |
| `.btn.icon` | 24 (sm) / 32 | 24 / 32 (`.lg`) | 0 | — | 4 | — | — | — |
| `.btn.naked:hover`, `.btn.on` | — | — | — | — | — | — | fundo foreground 10% (fg2) | — |
| `.btn.outline` | — | — | — | — | — | 1px fg4 | — | — |
| `.btn.primary` | 32 | auto | 0 12 | 6 | 4 | 1px accent | fundo accent, texto #031318 (hex fixo) | 500 14px |
| `.btn[disabled]` | — | — | — | — | — | — | opacidade .4, cursor default | — |
| `.input` | 32 | — | 0 10 | 8 | 4 | 1px fg4 | fundo bg | 12px |
| `.input.sm` | 24 | — | 0 8 | 8 | 4 | 1px fg4 | — | — |
| `.input.focus` | — | — | — | — | — | 1px accent | — | — |
| `.kbd` | 16 | auto | 0 4 | — | 3 | — | fundo n3, texto t-main | 500 10px/16px |
| `.pill` | 16 | auto | 0 6 | 4 | 8 | — | fundo n3, texto t-main | 10px/16px |
| `.menu` | auto | 186 | 9 0 | — | 5 | 1px outline | fundo n2 | — |
| `.mi` | auto | — | 5 14 | 8 | — | — | texto t-main | 12px |
| `.mi.hov` | — | — | — | — | — | — | fundo accent, texto #031318 | — |
| `.msep` | 1 | — | margem 4 0 | — | — | — | fundo outline | — |
| `.mhead` | auto | — | 5 14 | — | — | — | texto t-hint | 10px/12px, caixa alta, tracking .04em |
| `.tip` | auto | auto | 4 8 | 6 | 4 | 1px outline | fundo n3, texto t-main | 11px |
| `.card` | — | — | 14 | — | 8 | 1px outline | fundo fg1 | — |
| `.dot` | 8 | 8 | — | — | 50% | — | — | — |
| `.overline` | — | — | — | — | — | — | t-hint | 10px/12px, .02em, caixa alta |
| `.ic` / `.ic.s` / `.ic.xs` | 16 / 14 / 12 | = altura | — | — | — | traço 1.6, round | currentColor | — |

## Shell do app (compartilhado por 04, 05, 08, 09, 10 e baseline 03)

Estrutura idêntica nos artboards 1280×800: trilho 64 + sidebar 248 + coluna principal. Tudo **[H]** salvo onde indicado.

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.kt` raiz | 800 | 1280 | — | — | — | — | fundo bg, texto t-main | Roboto 12px/16px |
| Trilho `.rail` | 100% | 64 (flex none) | topo 0 (override); filhos centralizados | 8 | — | direita 1px outline | fundo n1 | — |
| Linha dos 3 pontos de janela | 34 | stretch | esquerda 8 | 8 | — | — | — | — |
| Ponto de janela | 12 | 12 | — | — | 50% | — | fundo n4 | — |
| Espaçador sob os pontos | 8 | — | — | — | — | — | — | — |
| Tile org "KT" (início) | 36 | 36 | — | — | 10 | 2px #E5A01A (hex fixo) | fundo #1c1606, texto #E5A01A (hex fixos) | 700 13px/16px |
| Divisor do trilho | 1 | 24 | — | — | — | — | fundo outline | — |
| Tile org "P" (ativo) | 36 | 36 | — | — | 10 (`.active`) | 1px rgba(229,200,120,.5) | fundo rgba(229,200,120,.32), texto #F5E7B0 (hex fixos) | 700 15px/16px |
| Marca ativa do trilho `.railmark` | 28 | 3 | — | — | 0 3px 3px 0 | — | fundo foreground | posição left -14, top 4 |
| Tile "+" (novo) | 36 | 36 | — | — | 8 | 1px tracejada n4 | fundo transparent, texto t-sub | — |
| Botão Configurações (trilho) | auto | auto | 10 12 | — | — | — | t-sub | ícone 16 |
| Sidebar `.sidebar` | 100% | 248 (flex none) | — | — | — | direita 1px outline | fundo n1 | — |
| Cabeçalho da sidebar | 34 | 100% | 0 8 0 16 | 8 | — | inferior 1px outline | — | título 600 |
| Ponto de cor do projeto | 8 | 8 | — | — | 50% | — | #E5E3A0 (hex fixo) | — |
| Busca `.input.sm` | 28 (override) | 100% | wrapper 10 8 6 | 8 | 4 | 1px fg4 | texto t-hint | 12px |
| Cabeçalho "Projetos" | auto | 100% | 6 16 4 | — | — | — | overline; contador t-hint | contador 10px |
| Lista de projetos | — | — | — | 2 | — | — | — | — |
| `.prow` | auto | margem 0 8 | 7 8 7 10 | 8 interno | 4 | 1px transparent | — | — |
| `.prow.active` | — | — | — | — | — | 1px fg3 | fundo fg2 | nome 600 |
| Linha de branch | — | — | esquerda 22; margem-topo 2 | 4 | — | — | t-hint, mono | 10px |
| Rodapé "Novo projeto" | auto | 100% | 8 | — | — | superior 1px outline | botão `.btn.sm.outline` largura 100% | 12px |
| Coluna principal | — | grow | — | — | — | — | — | — |
| Topbar `.topbar` | 34 | 100% | 0 8 | 8 | — | inferior 1px outline | fundo n1 | — |
| `.ptab` | 26 | 120 / 132 (inline) | 0 24 0 10 | 6 | 4 | 1px transparent | texto t-sub | 12px; min 72 / max 220 |
| `.ptab.active` | — | — | — | — | — | 1px fg4 | fundo fg2, texto t-main | — |
| `.ptab .x` | 12 | 12 | — | — | — | — | — | posição absolute right 4, top 6 |
| Nova aba `.btn.sm.icon.naked` | 24 | 24 | 0 | — | 4 | — | — | ícone 14 |
| Launcher `.launcher` | 24 | 240 | 0 10 | 8 | 4 | 1px outline | fundo bg, texto t-hint | 12px |
| Controles de janela (3 spans) | 34 | 46 cada | — | — | — | — | t-sub | ícone 14; margem-direita -8 |

Textos do shell: "Buscar projetos...", "Projetos", "Novo projeto", "fixture · parity", "pwsh · api", "Nova aba", "Controle de versão" (aria), "Configurações" (aria), "main", "fixture", "admin-panel", "parity".

## Elementos novos do navegador (CSS base, **[P]**)

Medidas canônicas definidas em `kikito.css` e usadas em 04–10.

| Classe | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.omni` | 28 | grow | 0 10 | 8 | 14 | 1px outline | fundo bg | 12px |
| `.omni.focus` | — | — | — | — | — | 1px accent | — | — |
| `.btab` | 26 | inline (130–180) | 0 24 0 10 | 6 | 4 | 1px transparent | texto t-sub | 12px; min 72, max 200 |
| `.btab.active` | — | — | — | — | — | 1px fg4 | fundo fg2, texto t-main | — |
| `.btab .x` | 12 | 12 | — | — | — | — | — | absolute right 4, top 6 |
| `.gchip` | 22 | auto | 0 8 | 6 | 11 | 1px outline | texto t-sub | 11px |
| `.gchip.active` | — | — | — | — | — | 1px fg4 | fundo fg2, texto t-main | — |
| `.lease` | 24 | auto | 0 8 | 6 | 4 | 1px accent | fundo acc2, texto t-main | 11px |
| `.lease.human` | — | — | — | — | — | 1px --yellow | fundo rgba(229,160,26,.18) | — |
| `.banner` | 32 | 100% | 0 12 | 10 | — | inferior 1px outline | — | 12px |
| `.page` | — | — | — | — | — | — | fundo #fff, texto #1b1b1b (conteúdo da página, hex fixo) | Roboto |
| `.term` | — | — | — | — | — | — | fundo bg, texto t-main | Hack 13px/18px |

Barras do navegador (repetidas em 04, 05, 08, 09, 10):

| Barra | Altura | Padding | Gap | Borda | Fundo |
|---|---|---|---|---|---|
| Grupos (04, 05) | 30 | 0 8 | 6 | inferior 1px outline | n1 |
| Abas do navegador | 34 | 0 8 | 4 | inferior 1px outline | n1 |
| Endereço | 40 | 0 8 | 4 | inferior 1px outline | n1 |

Botões de navegação (voltar, avançar, recarregar, menu, ferramentas de dev): `.btn.icon.naked` com `width:28px;height:28px` inline, raio 4, ícone 16 (`.ic`). Espaçadores de 4px ladeiam a omnibox em 04.

## Divergências globais

Ver o fim de cada doc para as divergências específicas. Resumo das transversais:

1. Cores em hex fixo no shell **[H]** (tile KT `#E5A01A`/`#1c1606`, tile P, ponto de projeto `#E5E3A0`), apesar da regra "nunca hex fixo". O CSS herdado já faz isso; registrado como está.
2. `.mi.hov` e `.btn.primary` usam `#031318` fixo para o texto sobre accent.
3. Topbar de 04 e 05 tem botão "Controle de versão"; 08, 09 e 10 não têm (e 03 tem além disso "Painel" e "Caixa de entrada").
4. Largura do trilho é 64 no CSS, mas o tile de 36 fica em coluna centralizada; o `.railmark` usa left -14, que o posiciona fora do tile.
