# 07 · Settings › Navegador

Artboard `Navegador-Config.dc.html`, 1280×800. Tokens e componentes base: ver [README](README.md). Este artboard **não** inclui o trilho de 64 nem a sidebar de projetos: a navegação de configurações ocupa o lado esquerdo. **[H]** herdado (padrão de Settings), **[P]** proposta (página "Navegador").

## Estrutura

`.kt` 1280×800 em linha: navegação de settings 220 + coluna de conteúdo `grow` (`overflow:hidden`). Conteúdo: topbar 34 + corpo (padding 18 40, gap 14, `max-width:860`).

## Navegação de settings

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte | Origem |
|---|---|---|---|---|---|---|---|---|---|
| Coluna | 100% | 220 (flex none) | 12 8 | 2 | — | direita 1px outline | fundo n1 | — | H |
| Overline "Configurações" | 12 (+padding) | — | 6 10 | — | — | — | t-hint | `.overline` 10/12 | H |
| Item `.prow` (margin 0) | auto | — | 6 10 | — | 4 | 1px transparent | texto t-sub | 12px | H |
| Item `.prow.active` "Navegador" | auto | — | 6 10 | — | 4 | 1px fg3 | fundo fg2; texto t-main (herdado), peso 600 | 600 12px | P (item novo) |

Itens (ordem): Geral, Aparência, Scripting, **Navegador**, Atalhos.

## Topbar da página

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.topbar` | 34 | 100% | 0 8 | 8 | — | inferior 1px outline | fundo n1 | — |
| Título "Configurações › Navegador" | — | auto | — | — | — | — | t-main | 600 12px |
| Fechar `.btn.sm.icon.naked` | 24 | 24 | 0 | — | 4 | — | naked | ícone 14 |

## Cartão de runtime **[P]**

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.card.row` | auto | 100% (máx 860 do corpo) | 14 16 | 12 | 8 | 1px outline | fundo fg1 | — |
| Ponto de status `.dot` | 8 | 8 | — | — | 50% | — | `--green` (status) | — |
| Coluna de texto | auto | grow | — | 2 | — | — | — | — |
| Título "Runtime pronto" | 20 | — | — | — | — | — | t-main | 600 14px/20px |
| Subtítulo | 16 | — | — | — | — | — | t-sub | 12px |
| Botão "Copiar diagnóstico" (`.btn.sm.outline`) | 24 | auto | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |

Subtítulo literal: "WebView2 · perfil global em Kikito/BrowserProfile · 7 páginas abertas · 2 leases".

## Seção "Dados do navegador · globais" **[P]**

Seções: coluna com gap 10. Overline "Dados do navegador · globais" (t-hint, 10/12). Descrição: t-sub 12px/16px: "Login, cookies e histórico são compartilhados entre todos os projetos e organizações. Apagar histórico não apaga cookies."

Lista (grupo): borda 1px outline, raio 8, sem fundo. Linhas: padding 10 14, gap 12, separador inferior 1px outline (exceto última).

| Linha | Título (t-main 12px) | Subtítulo (t-hint 12px) | Ações |
|---|---|---|---|
| Histórico | Histórico | Retenção: 90 dias | "Ver histórico" `.btn.sm.outline`; "Limpar…" `.btn.sm.outline.danger` (texto #F0705F hex fixo) |
| Cookies | Cookies e dados de sites | Afeta todos os projetos | "Limpar…" danger |
| Downloads | Downloads | `D:/Downloads` (t-hint, mono) | "Alterar pasta" `.btn.sm.outline` |

## Seção "Automação por agentes" **[P]**

Overline "Automação por agentes". Lista com 3 linhas (padding 10 14, gap 12, borda raio 8):

| Linha | Título | Subtítulo (t-hint) | Valor |
|---|---|---|---|
| 1 | Permitir agentes neste computador | Usa Scripting. Desligar revoga todas as conexões | Ligado |
| 2 | Um grupo de abas por terminal | Agentes no mesmo projeto não dividem páginas por acaso | Ligado |
| 3 | Arquivar abas ao fechar o terminal | Não apaga histórico nem login | Desligado |

Valores como `.pill`: "Ligado" = altura **20**, padding **0 10**, raio 8, fundo accent, texto #031318 (hex fixo), fonte 10px/16px; "Desligado" = altura 20, padding 0 10, fundo n3, texto t-main. **Não são toggles**: o design usa pills estáticas; controle interativo não especificado.

Linha de botões (gap 8): "Copiar instruções para minha LLM" e "Copiar configuração MCP" (`.btn.sm.outline`, ícone copiar 14, gap 6).

Bloco de código: `.mono`, fundo bg, borda 1px outline, raio 4, padding 10 12, 11px/16px, texto t-sub. Conteúdo literal: `{ "mcpServers": { "kikito-browser": { "command": "kikito-browser", "args": ["mcp"] } } }`.

Nota: "Nenhum token ou segredo CDP entra no texto copiado." (t-hint, 11px/16px).

## Seção "Clientes conectados" **[P]**

Lista (borda 1px outline, raio 8). Linhas: padding **8 14** (diferente de 10 14), gap 12.

| Linha | Ícone | Nome | Lease | Ação |
|---|---|---|---|---|
| 1 | agente 14 accent | Codex · fixture · pwsh api | `.lease` padrão: "Controlando 2 abas" (24, 0 8, raio 4, borda accent, fundo acc2, 11px) | "Revogar" `.btn.sm.outline` |
| 2 | agente 14 accent | Claude · fixture · pwsh web | `.lease` com fundo transparent, borda fg4, texto t-sub: "Ocioso" | "Revogar" |

## Estados registrados

- Ativo: item "Navegador" na navegação.
- Perigo: botões "Limpar…" (danger).
- Estado de runtime: ponto verde "Runtime pronto"; outros estados (ausente, iniciando) vêm de 06.
- Não especificados: hover/foco dos itens `.prow` (herdam `.prow.active` apenas), estado desabilitado das linhas quando o master "Permitir agentes" está "Desligado", foco dos botões.

## Divergências e ambiguidades

1. Navegação de settings tem 220 de largura, enquanto a sidebar de projetos é 248; o trilho de 64 sumiu. Não está claro se Settings é uma pane (com trilho+sidebar) ou tela cheia; o artboard mostra tela cheia.
2. `max-width:860` com `padding 18 40` num corpo de 1060: o conteúdo fica alinhado à esquerda, sem centralização. Intencional ou omissão?
3. Pills "Ligado/Desligado" se parecem com toggles mas não têm estado interativo, trilho nem thumb. Decidir se são toggles reais (tamanho, foco, desabilitado).
4. Padding vertical difere entre listas: 10 14 (Dados, Automação) e 8 14 (Clientes).
5. Itens `.prow` em Settings usam `margin:0` e padding 6 10, enquanto na sidebar de projetos são `margin 0 8` e `7 8 7 10`; reaproveitamento parcial da classe via override inline.
6. O item ativo aplica `font-weight:600` e não define `color` (herda t-main); os inativos usam t-sub inline.
7. "Limpar…" usa U+2026; botões danger ficam em outline com texto #F0705F (hex fixo), sem fundo vermelho.
8. Subtítulo do runtime cita caminho "Kikito/BrowserProfile" com barra normal, enquanto o diretório de downloads usa "D:/Downloads" (também barras normais, mas formato de plataforma Windows ambíguo).
