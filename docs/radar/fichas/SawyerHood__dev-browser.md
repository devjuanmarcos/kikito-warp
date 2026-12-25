# SawyerHood/dev-browser

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 6793 em 2026-12-25 |
| Último push | 2026-11-03 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript, Bun, Puppeteer |
| Windows | não: o README diz que Windows ainda não é suportado |

## O que é
Linha de comando em que o agente escreve um script curto de Puppeteer e recebe só o resultado. As páginas têm nome e continuam abertas entre os scripts.

## Como funciona
O comando fala com um processo de fundo que guarda os navegadores (`src/daemon/browsers.ts`) e as páginas nomeadas (`src/daemon/pages.ts`). O script roda num contexto próprio (`src/daemon/run.ts`) com páginas ampliadas (`src/page/extend.ts`).

## Respostas às perguntas

**Abas por agente.** A página é pedida pelo nome: `getPage("checkout")` devolve a mesma aba sempre. O mapa nome para `targetId` fica em disco, por navegador. Não há dono: dois agentes que usem o mesmo nome dividem a aba, e `listPages` mostra as de todos. O navegador aberto por ele fecha após 30 min parado; páginas sem nome não fecham sozinhas.

**Comandos:**

| Onde | Nomes |
|---|---|
| Linha de comando | run, -e, pages, browsers, status, stop, install, install-skill, chrome, mcp, help; opções --browser, --connect, --headless, --timeout, --json |
| MCP | dev_browser_run, dev_browser_pages, dev_browser_browsers, dev_browser_stop, dev_browser_help |
| No script | browser.getPage, newPage, listPages, closePage; page.snapshot(scope, interactive, depth, track, boxes, urls, maxChars), page.ref, page.shot(fullPage, clip, maxEdge), page.waitForLoad, page.fill e toda a API do Puppeteer |

**Emulação.** Nenhuma ferramenta própria: usa a do Puppeteer dentro do script. Tamanho e escala da captura são tratados por `page.shot`.

**Leitura.** YAML de acessibilidade com refs `e5` e `f1e5`, iframes de qualquer origem, shadow DOM aberto, corte em 20 mil caracteres e `track`, que devolve a diferença desde a última leitura do mesmo nome (`src/page/snapshot/snapshot.ts`).

**Esperas.** `src/page/wait-for-load.ts`: 300 ms sem pedido novo e 200 ms sem mudança no DOM, teto de 3 s, sem lançar erro. Um prazo único vale para o script inteiro (30 s). Diálogos são recusados e relatados; `beforeunload` é aceito.

**Conexão CDP.** Porta, HTTP, WebSocket ou um canal local com uma mensagem CDP por linha, inclusive pipe do Windows (`src/daemon/sources/socket.ts`).

**Instruções ao agente.** Ajuda por tópicos (`docs/help.md`) e skill curta (`skills/dev-browser/SKILL.md`): olhar, agir, conferir com a verificação mais barata.

## O que aproveitar no Kikito

### Contrato para o navegador dentro de outro programa
- **O que a pessoa ganha:** Puppeteer e Playwright podem usar o navegador do Kikito vendo só as abas permitidas.
- **Como fizeram:** documentam o mínimo que o programa dono precisa responder: `Target.setDiscoverTargets`, `setAutoAttach`, `attachToTarget`, `getTargets`, `createTarget`, `closeTarget`, `Browser.getVersion` e sessões com `sessionId`. `docs/bb-integration.md`
- **Detalhe que importa:** recomendam uma tabela própria de alvos, expondo só as telas do agente e nunca a interface do programa. É o desenho do proxy que falta no Kikito.

### Trabalhar atrás sem roubar o foco
- **O que a pessoa ganha:** o agente clica e captura enquanto a pessoa usa outra janela.
- **Como fizeram:** em navegador alheio, a página recebe foco emulado e nunca é trazida à frente. `src/page/extend.ts`, decisão em `docs/design-decisions.md`
- **Detalhe que importa:** aba de fundo pode não gerar quadro para a captura. Só ela, após 2 s sem resposta, vai à frente.

### Página com nome
- **O que a pessoa ganha:** o agente retoma "login" ou "checkout" sem guardar id.
- **Como fizeram:** nome para `targetId` em arquivo; nome cuja aba sumiu é recriado. `src/daemon/pages.ts`
- **Detalhe que importa:** a busca e a criação ficam sob uma trava. Sem ela, pedidos simultâneos criam abas repetidas.

### Captura que serve para clicar
- **O que a pessoa ganha:** a posição na imagem é a posição do clique, em qualquer DPR.
- **Como fizeram:** JPEG em pixels de CSS, com lado máximo de 1568 e a escala informada quando reduz. `src/page/shot.ts`
- **Detalhe que importa:** devolve caminho, largura, altura e escala; a imagem só entra na conversa se o agente abrir o arquivo.

### Erro que diz onde parou
- **O que a pessoa ganha:** o agente retoma do ponto certo depois da falha.
- **Como fizeram:** o erro traz a chamada em curso e, para cada página tocada, nome, endereço e título. `src/daemon/errors.ts`, `src/daemon/run.ts`
- **Detalhe que importa:** script vencido vira zumbi e suas chamadas passam a ser recusadas, para não agir depois do prazo.

## Ressalvas
- O contexto do script não é uma barreira de segurança; o próprio projeto avisa.
- Exige que o agente saiba Puppeteer. Vale mais como fonte de ideias do que como substituto das ferramentas atuais.
- Sem versão nova desde novembro de 2026.
