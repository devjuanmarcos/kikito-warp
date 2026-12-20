# 06 · Estados do navegador

Artboard `Navegador-Estados.dc.html`, **1440×960**. Tokens e componentes base: ver [README](README.md). Tudo neste artboard é **[P]** (proposta); só a hierarquia (mensagem, ação, atalho) é declarada como igual à do canvas vazio atual **[H]** ("Projeto quietinho. Abro um terminal?" + botão "Nova aba" + atalho).

## Layout da prancha

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| `.kt` raiz | 960 | 1440 | 48 | 24 (coluna) | — | — | fundo bg | 12px/16px |
| Cabeçalho (coluna) | auto | — | — | 6 | — | — | — | — |
| Overline | 12 | — | — | — | — | — | t-hint | `.overline` 10/12, .02em, caixa alta |
| Título h1 | 28 | — | margem 0 | — | — | — | t-main | 600 23px/28px Roboto |
| Descrição | 20 | máx 760 | — | — | — | — | t-sub | 14px/20px |
| Grade de cartões | — | 100% (1344 úteis) | — | 20 | — | — | — | 3 colunas `minmax(0,1fr)` (434,67 cada) |

Textos do cabeçalho: overline "Estados vazios, de carregamento e de erro"; título "Cada falha tem texto, causa e saída"; descrição "Metadados e URLs sempre preservados. Um renderer que cai não fecha outros projetos nem o terminal. Hierarquia igual à do canvas vazio atual: mensagem, ação, atalho."

## Anatomia do cartão de estado (igual para os 9)

| Elemento | Altura | Largura | Padding | Gap | Raio | Borda | Cor | Fonte |
|---|---|---|---|---|---|---|---|---|
| Cartão | 232 | 1fr | — | — | 8 | 1px outline; `overflow:hidden` | — | — |
| Cabeçalho do cartão | 26 | 100% | 0 12 | — (justify space-between) | — | inferior 1px outline | fundo n1 | — |
| Código (esquerda) | — | auto | — | — | — | — | t-sub | mono 10px |
| Local (direita) | — | auto | — | — | — | — | t-hint | `.overline` 10/12 |
| Corpo | grow (206) | 100% | 0 24 | 8 | — | — | fundo bg; centralizado; texto centralizado | — |
| Ícone de estado | 24 | 24 | — | — | — | — | token de tom (abaixo) | `.ic`, traço 1.6 |
| Título | 20 | auto | — | — | — | — | t-main | 600 14px/20px |
| Corpo de texto | 16/linha | máx 300 | — | — | — | — | t-sub | 12px/16px |
| Linha de ações | 24 | auto | margem-topo 4 | 8 | — | — | — | — |
| Ação primária `.btn.sm.outline` | 24 | auto | 0 8 | 6 | 4 | 1px fg4 | t-main | 500 12px |
| Ação alternativa `.btn.sm.naked` | 24 | auto | 0 8 | 6 | 4 | — | t-sub (override) | 500 12px |

## Os 9 estados

Origem: todos **[P]**. Tons: `--yellow` e `--err` são status (hex fixo no CSS); `--accent` e `--t-sub` são tokens do tema.

| # | Código (`s.code`) | Local | Ícone (path) | Tom | Título | Texto | Ação | Alternativa |
|---|---|---|---|---|---|---|---|---|
| 1 | `runtime_ausente` | pane | alerta | `--yellow` | Motor de navegação indisponível | O runtime WebView2 não foi encontrado nesta máquina. Terminais e projetos continuam funcionando. | Abrir diagnóstico | Instalar runtime |
| 2 | `inicializando` | pane | recarregar (seta circular) | `--accent` | Iniciando o navegador… | Primeiro uso na sessão: o perfil global está sendo aberto. As abas restauram sob demanda. | Cancelar | Detalhes |
| 3 | `projeto_sem_abas` | pane | globo | `--t-sub` | Este projeto ainda não tem páginas | Digite um endereço ou abra o app local do projeto. O login global já vale aqui. | Nova aba  Ctrl T | Abrir localhost:3000 |
| 4 | `navegacao_falhou` | aba | alerta | `--yellow` | Não foi possível abrir localhost:3000 | Conexão recusada. O servidor de desenvolvimento pode não estar rodando. | Tentar de novo | Copiar URL |
| 5 | `tls_invalido` | aba | escudo com X | `--err` | Certificado inválido | expired.example.com apresentou um certificado expirado. A conexão não é segura. | Voltar | Detalhes técnicos |
| 6 | `renderer_caiu` | aba | alerta | `--err` | Esta página parou de responder | URL e título preservados. Outras abas e projetos não foram afetados. | Recarregar aba | Fechar aba |
| 7 | `cdp_expirou` | agente | info (círculo com i) | `--yellow` | Conexão do agente expirou | O lease de Codex · api terminou. Nenhuma ação será repetida automaticamente. | Reconectar agente | Manter manual |
| 8 | `sessao_ambigua` | cli | info | `--yellow` | Terminal sem projeto definido | kikito-play não conseguiu resolver o projeto deste shell. Escolha explicitamente; não usamos o terminal em foco. | Escolher projeto | Copiar comando |
| 9 | `login_bloqueado` | aba | seta para fora (link externo) | `--yellow` | Este provedor bloqueia login embutido | O Google recusa OAuth em webviews. Entre pelo navegador externo e volte; o perfil do Opera não é importado. | Abrir no navegador externo | Entendi |

Paths SVG literais: alerta `M12 4l9 16H3zM12 10v4M12 17h.01`; info `M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 8v5M12 16h.01`; globo `M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18`; recarregar `M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5`; escudo `M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM9 9l6 6M15 9l-6 6`; externo `M14 4h6v6M20 4l-9 9M18 14v5H5V6h5`.

Grade 3×3 em ordem de leitura: linha 1 = 1, 2, 3; linha 2 = 4, 5, 6; linha 3 = 7, 8, 9.

## Estados interativos

Cada cartão mostra só o estado de repouso. Ações usam os estados do `.btn`: hover (`.naked:hover` fundo fg2; `.outline` sem regra de hover própria), desabilitado (opacidade .4). Foco, pressionado e carregando das ações não aparecem.

## Divergências e ambiguidades

1. Altura total: 48 + (28 + 12 + 20 + 12 gaps) + 24 + (232×3 + 20×2) ≈ 880 + 48 = 928 ≤ 960, ok, mas o artboard usa `overflow:hidden`; sem folga para uma quarta linha.
2. O estado 3 mistura texto e atalho num único rótulo: "Nova aba  Ctrl T" (dois espaços, sem `.kbd`). O baseline 03 usa `.kbd` separados. Ambiguidade: o atalho deve virar `.kbd`?
3. O estado 9 é de "aba" mas a alternativa é "Entendi" (dispensar); nas demais, `alt` é ação de saída. Semântica de "dispensar" não definida.
4. Tom do estado 5 (`--err`) vs 6 (`--err`) vs `--yellow` para falhas de rede (4): critério de gravidade não está documentado.
5. O texto do estado 9 cita "Google" e "Opera" (marcas); se virar string localizada, decidir se a cópia deve ser genérica.
6. Ícone 24 aqui contrasta com `.ic` 16 padrão do chrome: é exceção de empty-state, não herdada do canvas vazio atual (cujo botão usa ícone 16).
7. O local "cli" (estado 8) não é uma superfície do navegador; é feedback do `kikito-play` no shell.
8. Reticências em "Iniciando o navegador…" é o caractere U+2026, não três pontos.
