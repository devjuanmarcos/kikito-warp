# 10 · Capturar para o Figma

Artboard `Navegador-Capture.dc.html`, 1280×800. Shell e tokens: ver [README](README.md). Topbar/sidebar/abas/endereço idênticos a 09; botão "Capturar para o Figma" ativo. Tudo é **[P]**.

## Estrutura

Navegador: abas 34 → endereço 40 → página (grow, `position:relative`, `display:flex`). Sobrepostos (absolute no `.kt`): popover (right 12, top 112) e toast de confirmação (left 560, bottom 20).

## Ferramentas de dev no endereço

Como 08/09, com **"Capturar para o Figma" `.on` + `aria-pressed="true"`** (fundo fg2); demais naked. 28×28, raio 4, ícone 16.

## Página e seleção em andamento **[P]**

| Elemento | Altura | Largura | Posição | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|
| `.page` | grow | grow | relative | — | — | fundo #fff (conteúdo da página) | — |
| Sidebar da página | auto | 200 (flex none) | — | — | — | fundo #f2f3f5; padding 20; gap 12 | — |
| Painel principal | auto | grow | — | — | — | padding 32; gap 20 | — |
| Cartões | 96 | 1fr (grade 3 col, gap 16) | — | 8 | — | #eef0f3 | — |
| Bloco inferior | 180 | 100% | — | 8 | — | #eef0f3 | — |
| **Retângulo de seleção** | 120 | 560 | absolute left 236, top 84 | 0 | **1.5px tracejada #19AAD8** (hex fixo) | fundo rgba(25,170,216,.12) | — |
| **Dica de seleção** `.tip.mono` | auto | auto | absolute left 236, top 210 | 4 | 1px outline | fundo n3 | mono 10px: "Seleção · 560 × 120" |

Os mesmos placeholders de página de 04 (títulos 22×220 #d8dbe0, barras 14×90, 10×140, 10×120 na sidebar) com valores hex fixos.

## Popover "Capturar para o Figma" **[P]**

`.menu` com overrides: largura **320**, padding **16**, raio **8**, fundo n2, borda 1px outline, sombra `0 8px 24px rgba(0,0,0,.4)`. Posição absolute `right:12; top:112`.

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Cabeçalho (coluna) | auto | 100% | — | 4 | — | — | — | — |
| Título | 20 | — | — | — | — | — | t-main | 600 14px/20px |
| Subtítulo | 16 | — | — | — | — | — | t-sub | 12px/16px |
| Segmentado (linha) | auto | 100% | 2 | 2 | 6 | 1px outline | fundo bg; margem-topo 12 | — |
| Segmento "Viewport" `.btn.sm.grow` | 24 | 1fr | 0 8 | 6 | 4 | — | t-sub | 500 11px |
| Segmento "Página inteira" | 24 | 1fr | 0 8 | 6 | 4 | — | t-sub | 500 11px |
| Segmento "Seleção" (`.on`) | 24 | 1fr | 0 8 | 6 | 4 | — | **fundo fg3** (override; `.on` seria fg2), texto t-main (sem override de cor) | 500 11px |
| Linha "Largura da captura" | auto | 100% | — | 8 | — | — | rótulo t-sub; valor "1280 px" t-main mono; ícone 12; margem-topo 10 | 11px |
| Linha "Incluir textos editáveis" | auto | 100% | — | 8 | — | — | rótulo t-sub; ícone check 12; margem-topo 6 | 11px |
| Pill "Ligado" | 16 | auto | 0 6 | 4 | 8 | — | fundo accent, texto #031318 (hex fixo) | 10px/16px |
| Botão "Copiar captura" `.btn.primary` | 32 | 100% | 0 12 | 6 | 4 | 1px accent | fundo accent, texto #031318 (hex fixo); ícone copiar 14; margem-topo 14 | 500 14px |
| Nota final | auto | 100% | — | — | — | — | t-hint; margem-topo 10 | 11px/16px |

Nota final literal: "Depois cole no Figma com `Ctrl` `V`. Arraste na página para escolher a área." (`Ctrl` e `V` em `.kbd`: 16, padding 0 4, raio 3, fundo n3, 500 10px/16px).

Textos: título "Capturar para o Figma"; subtítulo "Copie a tela atual e cole no Figma."; segmentos "Viewport", "Página inteira", "Seleção"; "Largura da captura" / "1280 px"; "Incluir textos editáveis" / "Ligado"; botão "Copiar captura".

## Toast de confirmação **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Toast (linha) | auto | auto | 10 14 | 10 | 8 | 1px outline | fundo n2; sombra `0 8px 24px rgba(0,0,0,.4)`; absolute left 560, bottom 20 | — |
| Ícone check | 16 | 16 | — | — | — | — | `--green` (status) | `.ic` |
| Título "Captura copiada" | — | — | — | — | — | — | t-main | 600 12px |
| Subtítulo "560 × 120 · cole no Figma" | — | — | — | — | — | — | t-sub | 11px |
| Botão "Desfazer" `.btn.sm.naked` | 24 | auto | 0 8 | 6 | 4 | — | t-main; margem-esquerda 8 | 500 12px |

## Estados registrados

- Ativo: botão da ferramenta, segmento "Seleção", pill "Ligado".
- Hover: `.btn.naked:hover` nos segmentos inativos e "Desfazer".
- Em andamento: retângulo tracejado e dica de seleção durante o arraste.
- Não especificados: segmentos "Viewport" e "Página inteira" ativos (largura/seleção ocultas?), desabilitado enquanto copia, erro de captura, duração/auto-dismiss do toast, alternância do pill "Incluir textos editáveis".

## Divergências e ambiguidades

1. **Largura inconsistente**: popover diz "Largura da captura 1280 px" mas a seleção ativa mede 560 × 120 e o toast "560 × 120". Não está definido se "Largura da captura" ainda se aplica no modo Seleção (parece só para Viewport/Página inteira).
2. O segmento "Seleção" ativo usa `background:var(--fg3)` inline, enquanto o padrão de ativo no CSS é fg2 (`.btn.on`). Os segmentos inativos têm texto t-sub inline; o ativo fica em t-main.
3. O pill "Ligado" tem altura 16 aqui, mas 20 em 07 (override inline lá). Dois tamanhos para o mesmo componente.
4. Toast em `left:560` (posição fixa) não se alinha ao popover (right 12) nem à seleção (left 236 dentro da página); deveria centralizar na janela ou na página.
5. Seleção com borda 1.5px (meio pixel) e cor hex fixa #19AAD8 (igual ao accent escuro, mas não tokenizada; no tema claro seria #00C2FF).
6. Popover usa `.menu` mas com padding 16 e raio 8 (`.dialog`/`.card` usam raio 8 e padding 14): é um híbrido de menu, dialog e card; classe base não está definida.
7. O texto "Copie a tela atual e cole no Figma." contradiz o modo "Seleção" (copia área, não a tela atual); título sem variação por modo.
8. Atalho `Ctrl V` escrito com dois `.kbd` separados por espaço; em 04, atalhos usam um único `.kbd` ("Ctrl T"). Padrão inconsistente.
