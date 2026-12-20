# 08 · Responsivo (breakpoints)

Artboard `Navegador-Responsivo.dc.html`, 1280×800. Shell e tokens: ver [README](README.md). Tudo que é ferramenta de dev (modo responsivo, barra do dispositivo, breakpoints, palco) é **[P]**; shell e barra de endereço herdam de 04.

## Estrutura vertical do navegador

topbar 34 → abas 34 → endereço 40 → barra do dispositivo 36 → breakpoints (padding 8 12 0, gap 6; faixa 22 + chips 22 + padding-bottom 8) → palco (grow). Não há barra de grupos neste artboard.

## Topbar do projeto (variação)

`.ptab` "pwsh · api" 120 inativa; `.ptab.active` "Navegador" 132 (**[P]**); Nova aba; launcher 240; **apenas** botão Configurações (sem "Controle de versão"); controles de janela. Medidas idênticas a 04.

Sidebar: `fixture` ativa **sem** ícone de agente (só contador "5"), `admin-panel` "2".

## Abas e endereço **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Barra de abas | 34 | 100% | 0 8 | 4 | — | inferior 1px outline | fundo n1 | — |
| `.btab.active` "Painel · localhost:3000" | 26 | 180 | 0 24 0 10 | 6 | 4 | 1px fg4 | fundo fg2 | 12px |
| Nova aba do navegador | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 |
| Barra de endereço | 40 | 100% | 0 8 | 4 | — | inferior 1px outline | fundo n1 | — |
| Voltar / Avançar (disabled) / Recarregar | 28 | 28 | 0 | — | 4 | — | naked | ícone 16 |
| `.omni` | 28 | grow | 0 10 | 8 | 14 | 1px outline (sem foco); margem 0 4 | fundo bg | 12px |

### Ferramentas de dev (na barra de endereço, depois da omnibox)

| Botão (aria-label) | Altura | Largura | Estado neste artboard | Ícone |
|---|---|---|---|---|
| Modo responsivo | 28 | 28 | **ativo** (`.on`, `aria-pressed="true"`, fundo fg2) | retângulo vertical 10×18 com linha de home |
| Inspecionar elemento | 28 | 28 | naked | cursor |
| Capturar para o Figma | 28 | 28 | naked | câmera |
| Menu do navegador | 28 | 28 | naked | três pontos |

Raio 4, ícone 16, gap 4 entre botões, sem espaçadores de 4px adicionais.

## Barra do dispositivo **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Barra | 36 | 100% | 0 12 | 8 | — | inferior 1px outline | fundo n1 | — |
| Seletor "Responsivo" (`.btn.sm.outline`, gap 6) + chevron-down 12 | 24 | auto | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |
| Campo largura `.input.sm.mono` "375" | 24 | 58 | 0 8 (centralizado) | 8 | 4 | 1px fg4 | fundo bg, texto t-main | mono 11px |
| Separador "×" | — | auto | — | — | — | — | t-hint | 12px |
| Campo altura `.input.sm.mono` "812" | 24 | 58 | idem | 8 | 4 | 1px fg4 | idem | mono 11px |
| Girar `.btn.sm.icon.naked` | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 |
| Divisor vertical | 16 | 1 | — | — | — | — | fundo outline | — |
| "Ajustar · 66%" + chevron (`.btn.sm.naked`) | 24 | auto | 0 8 | 6 | 4 | — | t-main | 500 11px |
| "DPR 2,0" + chevron | 24 | auto | 0 8 | 6 | 4 | — | t-main | 500 11px |
| "Rede: sem limite" + chevron | 24 | auto | 0 8 | 6 | 4 | — | t-main | 500 11px |
| Espaçador | — | grow | — | — | — | — | — | — |
| "Capturar 375 px" (`.btn.sm.outline`, ícone câmera 14) | 24 | auto | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |
| Sair do modo responsivo `.btn.sm.icon.naked` | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 (X) |

## Breakpoints **[P]**

Container: coluna, padding **8 12 0**, gap 6, fundo n1, borda inferior 1px outline.

Faixa proporcional (linha, gap **3**, altura 22). Cada segmento: altura 22, raio 4, borda 1px, padding 0 8, `justify-content:space-between`, 11px; `min-width:0`; largura por `flex:<n> 1 0`:

| Segmento | flex | Faixa (mono 11px t-hint) | Estado | Fundo | Borda | Texto |
|---|---|---|---|---|---|---|
| Mobile | 640 | 0 – 639 | **ativo** (largura 375 cai aqui) | acc2 | accent | t-main |
| Tablet | 384 | 640 – 1023 | inativo | fg1 | outline | t-sub |
| Desktop | 416 | ≥ 1024 | inativo | fg1 | outline | t-sub |

Chips de preset (linha, gap 6, `flex-wrap`, padding-bottom 8): `.gchip` (altura 22, padding 0 8, raio 11, 11px): 320, **375 (ativo: fundo fg2, borda fg4, t-main)**, 768, 1024, 1280, 1440; "+ breakpoint" com borda **tracejada**. Nota t-hint 10px, margem-esquerda 8: "Presets lidos de tailwind.config / CSS do projeto (proposta)".

## Palco **[P]**

| Elemento | Altura | Largura | Padding | Raio | Borda/sombra | Cor | Fonte |
|---|---|---|---|---|---|---|---|
| Palco | grow | grow | — | — | — | fundo **n2**; centraliza o frame | — |
| Rótulo superior "375 px" | — | auto | — | — | — | t-hint; absolute top 8, left 50%, translateX(-50%) | mono 10px |
| Frame do dispositivo | 380 | 247 | — | 2 | sombra `0 0 0 1px` fg3; overflow hidden | fundo #fff (conteúdo da página) | — |
| Rótulo lateral "812 px" | — | auto | — | — | — | t-hint; absolute right 8, top 50%; `writing-mode:vertical-rl` | mono 10px |
| Tooltip de ajuda `.tip` | auto | auto | 4 8 | 4 | 1px outline | fundo n3; absolute left 16, bottom 12 | 10px |

Conteúdo do frame (hex fixo, conteúdo da página): cabeçalho 32 (#2f6fed, padding 0 12, barra 8×60 rgba(255,255,255,.7) raio 2); corpo padding 14, gap 10: título 12×120 (#d8dbe0, raio 3), três cartões altura 60 (#eef0f3, raio 6).

Texto do tooltip: "Arraste as bordas para redimensionar · atalho Ctrl+Shift+M".

## Estados registrados

- Ativo: botão "Modo responsivo" (`.on`, `aria-pressed`), segmento "Mobile", chip "375".
- Desabilitado: Avançar.
- Não definidos: hover dos chips/segmentos, foco nos campos 375/812, estado de arraste das bordas (alças), erro de dimensão inválida, rotação (paisagem).

## Divergências e ambiguidades

1. **Escala do frame**: o rótulo diz "Ajustar · 66%", largura 247 = 375 × 0,66 (arredondado de 247,5), mas altura 380 ≠ 812 × 0,66 (≈ 536). A proporção do frame não corresponde a 375×812; provavelmente cortado para caber no palco (altura útil do palco é menor que 536).
2. Faixa de breakpoints mistura unidade: `flex:640/384/416` somam 1440; a faixa representa 0–1440 mas "Desktop ≥ 1024" ocupa 416, coerente só até 1440. Chip 1280 e 1440 não têm marcador na faixa.
3. O rótulo de largura e o campo "375" aparecem duplicados (campo, rótulo "375 px", botão "Capturar 375 px"); qual é a fonte de verdade ao digitar não é definido.
4. "DPR 2,0" usa vírgula decimal (pt-BR); manter na UI.
5. Topbar sem "Controle de versão" (04 e 05 têm), e sem barra de grupos: este artboard simplifica o chrome.
6. Largura 58 dos campos é fixa; valores de 4 dígitos (1440) cabem em mono 11px, mas 5 dígitos não é tratado.
7. Os botões de ferramenta de dev no endereço não têm espaçadores de 4px em torno da omnibox, ao contrário de 04, onde há (`margin:0 4px` aqui vs `<div style="width:4px">` lá). Efeito visual idêntico (4px).
8. Presets "lidos de tailwind.config / CSS do projeto" é explicitamente rotulado como proposta no próprio artboard.
