# 09 · Inspecionar elemento

Artboard `Navegador-Inspecionar.dc.html`, 1280×800. Shell e tokens: ver [README](README.md). Topbar/sidebar/abas/endereço são idênticos a 08 (sem barra de grupos); diferença: botão "Inspecionar elemento" ativo. Tudo de inspeção é **[P]**.

## Estrutura

Navegador: abas 34 → endereço 40 → linha `grow` (`align-items:stretch`): página (grow) + painel de inspeção **420** (flex none).

## Ferramentas de dev no endereço

Idênticas a 08, com estado trocado: "Modo responsivo" naked; **"Inspecionar elemento" `.on` (`aria-pressed="true"`, fundo fg2)**; "Capturar para o Figma" naked; "Menu do navegador" naked. Todos 28×28, raio 4, ícone 16.

## Página com destaque **[P]**

`.page` (#fff, hex fixo), `position:relative`, padding 28, gap 18, coluna, `min-width:0`. Placeholders: título 20×160 (#d8dbe0, raio 3), grade 3 col gap 14 de cartões altura 84 (#eef0f3, raio 8), bloco altura 110.

### Overlay do alvo (box model sobre a página)

Contêiner relativo **160×76**. Camadas absolutas (cores fixas, status/conteúdo):

| Camada | Inset | Cor (hex/rgba fixo) | Significado |
|---|---|---|---|
| Margem | 0 | rgba(229,160,26,.35) | margem |
| Padding | 16 (esq/topo/dir/baixo) | rgba(28,160,90,.4) | padding |
| Conteúdo | 28 (todos os lados) | rgba(25,170,216,.55); centraliza "Salvar" (500 11px Roboto, #fff) | conteúdo |
| Rótulo `.tip` | left 0, top -30, nowrap | fundo n3 (`.tip`) | seletor + dimensões |

Conteúdo do `.tip`: `button.btn-primary` (mono 500, cor accent) + `104 × 20` (mono, t-hint). Padding 4 8, gap 6, raio 4, borda 1px outline, 11px.

Legenda (linha, gap 12, Roboto 11px/16px cor #6a7078): quadrados 10×10 `rgba(25,170,216,.7)` "conteúdo", `rgba(28,160,90,.7)` "padding", `rgba(229,160,26,.7)` "margem" (gap 4).

## Painel de inspeção (420) **[P]**

| Região | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Painel | 100% | 420 (flex none) | — | — | — | esquerda 1px **split** | fundo n1 | — |
| Barra de abas | 34 | 100% | 0 8 | 2 | — | inferior 1px outline | — | — |
| Escolher elemento `.btn.sm.icon.on` | 24 | 24 | 0 | — | 4 | — | fundo fg2 (ativo) | ícone 14 |
| Aba "Elementos" `.btn.sm.naked.on` | 24 | auto | 0 8 | 6 | 4 | — | fundo fg2, t-main | 600 12px |
| Abas "Console", "Rede", "Armazenamento" `.btn.sm.naked` | 24 | auto | 0 8 | 6 | 4 | — | t-sub | 500 12px |
| Espaçador | — | grow | — | — | — | — | — | — |
| "Acoplar embaixo", "Fechar painel" | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 |
| Linha de busca | 28 | 100% | 0 8 | 8 | — | inferior 1px outline | — | — |
| Campo busca `.input.sm.grow` | 20 | grow | 0 8 | 8 | 4 | 1px fg4 | fundo bg; placeholder t-hint | 11px; ícone lupa 12 |
| Árvore DOM `.tree.mono` | **196** | 100% | 6 8 | — | — | inferior 1px split | `overflow:hidden` | mono 11px/16px |
| Barra de sub-abas | 28 | 100% | 0 8 | 2 | — | inferior 1px outline | — | — |
| "Estilos" `.btn.sm.naked.on` | 24 | auto | 0 8 | 6 | 4 | — | fundo fg2 | 500 12px |
| "Calculado", "Layout", "Acessibilidade" | 24 | auto | 0 8 | 6 | 4 | — | t-sub | 500 12px |
| Controles ":hov  .cls  +" | — | auto | — | — | — | — | t-hint | 10px |
| Folha de estilos | **120** | 100% | 8 10 | — | — | — | `overflow:hidden` | mono 11px/16px |
| Box model | grow (`flex:1 1 0; min-height:0`) | 100% | 8 | 4 | — | superior 1px outline | centralizado | — |
| Rodapé de ações | auto | 100% | 8 | 8 | — | superior 1px outline | — | — |
| "Copiar seletor" / "Enviar ao agente" (`.btn.sm.outline.grow`) | 24 | 50% cada | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |

### Árvore DOM

Texto mono 11/16 em t-sub; indentação 14 por nível (14, 28). Linha selecionada: fundo acc2, margem 0 -8 (sangra), padding-left 36 e padding-right 8; tag em accent, valor de atributo em `--yellow` (status), texto "Salvar" t-main, marcador "== $0" em t-hint. Caminho (breadcrumb): t-hint 10px, margem-topo 6.

Literais da árvore: `<main class="painel">`, `<header>…</header>`, `<section class="cards">…</section>`, `▾ <form class="acoes">`, `<button class="btn-primary" type="submit">Salvar</button> == $0`, `<button class="btn-ghost">Cancelar</button>`, `</form>`, `</main>`; breadcrumb `main.painel › form.acoes › button.btn-primary`.

### Folha de estilos (literais)

`.btn-primary {` com "app.css:42" à direita em t-hint; propriedades (indent 14): `background` (nome em accent) + amostra 8×8 `#2f6fed` (borda 1px fg3) `#2f6fed;`; `padding: 6px 12px;`; `border-radius: 4px;`; `}`.

### Box model (diagrama)

| Camada | Largura | Padding | Fundo | Borda | Fonte |
|---|---|---|---|---|---|
| Margem | 230 | 14 22 | rgba(229,160,26,.25) | 1px **tracejada** rgba(229,160,26,.7) | rótulo "margem" t-hint 10px, absolute left 6 top 2 |
| Padding | auto | 12 20 | rgba(28,160,90,.28) | 1px rgba(28,160,90,.7) | rótulo "padding" t-hint 10px, left 6 top 0 |
| Conteúdo | auto | 6 0 | rgba(25,170,216,.4) | 1px accent | "104 × 20", mono |

Texto centralizado, 10px.

## Textos literais de UI

"Elementos", "Console", "Rede", "Armazenamento", "Estilos", "Calculado", "Layout", "Acessibilidade", "Buscar por texto, seletor ou XPath", "Copiar seletor", "Enviar ao agente", "Salvar", "Cancelar". Aria: "Escolher elemento na página", "Acoplar embaixo", "Fechar painel".

## Estados registrados

- Ativo: ferramenta Inspecionar (`.on`), cursor "Escolher elemento" (`.on`), aba "Elementos", sub-aba "Estilos", nó selecionado (acc2).
- Hover: `.btn.naked:hover`. Pendente: hover de linha da árvore (destaque do elemento na página), foco do campo de busca (`.input.focus` → borda accent), foco do painel.
- Não especificado: estados vazios do painel, abas Console/Rede/Armazenamento, painel acoplado embaixo.

## Divergências e ambiguidades

1. **Box model incoerente com a folha de estilos e com o overlay**: o CSS exibido diz `padding: 6px 12px`, mas o diagrama mostra padding de 12/20 (vertical/horizontal) e o overlay mostra padding 16 e conteúdo com inset 28 (conteúdo 104×20 = 160−56 × 76−56). Valores de padding (6/12 vs 12/20 vs 12/16) não batem entre as três representações. A margem do diagrama (14/22) também não bate com o overlay (inset 0 → margem implícita).
2. Dimensão "104 × 20" é consistente (160−56=104; 76−56=20) apenas se padding+margem somarem 28 por lado; isso não é a soma dos valores mostrados no CSS.
3. Altura do painel: 34 + 28 + 196 + 28 + 120 = 406; restante (box model + rodapé 8+24+8=40) para altura de 692 do painel (800 − 34 − 34 − 40 = 692): box model recebe 692 − 406 − 40 = 246. Folga grande vs o diagrama (~126), sem scroll definido.
4. Botão "Acoplar embaixo" existe, mas o artboard não mostra o painel acoplado; largura 420 só vale para o modo lateral.
5. Nome da camada "margem" fica por baixo da "padding" no overlay (ordem de empilhamento = margem inferior), coerente com DevTools.
6. Cores de status (`--yellow` em valores de atributo) e cores de box model (hex/rgba fixos) são fora-do-tema por design (convenção DevTools).
7. A barra de busca interna usa `.input.sm` com altura 20 (override), mais baixo que o `.input.sm` de 24.
