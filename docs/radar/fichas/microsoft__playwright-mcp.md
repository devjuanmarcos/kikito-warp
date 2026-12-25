# microsoft/playwright-mcp

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 41454 em 2026-12-25 |
| Último push | 2026-12-23 |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | TypeScript, Node |
| Windows | sim: o README traz a pasta de perfil no Windows |

Este repositório é só a embalagem. O código vive em `microsoft/playwright` (103414 estrelas, Apache-2.0, v1.66.1). Todo caminho que começa por `packages/playwright-core/` é de lá.

## O que é
Servidor MCP e linha de comando que dão a um agente o navegador do Playwright, guiado por leitura de acessibilidade em vez de imagem.

## Como funciona
O programa (`packages/playwright-core/src/tools/mcp/program.ts`) cria o navegador ou se conecta a um pronto (`packages/playwright-core/src/tools/mcp/browserFactory.ts`). Cada cliente ganha um contexto com suas abas (`packages/playwright-core/src/tools/backend/context.ts`). Toda ação passa pela aba (`packages/playwright-core/src/tools/backend/tab.ts`) e volta montada por `packages/playwright-core/src/tools/backend/response.ts`.

## Respostas às perguntas

**Abas por agente.** Depende do modo:
- padrão: um perfil por pasta de trabalho; um segundo cliente no mesmo perfil recebe erro e a sugestão de usar `--isolated`;
- `--isolated`: um BrowserContext por cliente, com cookies próprios;
- extensão: a sessão controla só as abas que o usuário escolheu e as que ela abriu, num grupo com título e cor;
- `--cdp-endpoint`: vê **todas** as abas do contexto padrão. Não há dono, e nada impede fechar a de outro.

Limpeza: inatividade de 1 h em modo sem janela (`packages/playwright-core/src/tools/backend/idleTimer.ts`), `--close-tabs-on-disconnect` na extensão e `close-all` e `kill-all` na linha de comando.

**Ferramentas** (prefixo `browser_`):

| Grupo | Nomes |
|---|---|
| Sempre ligadas | navigate(url), navigate_back, snapshot(target, depth, boxes, filename), find, click, hover, drag, drop, type, press_key, fill_form, select_option, file_upload, handle_dialog, wait_for, evaluate, run_code_unsafe, take_screenshot, resize(width, height), emulate_media, console_messages, network_requests, network_request, close, tabs(action, index, url, isolatedContext) |
| Rede | network_state_set, route, route_list, unroute |
| Armazenamento | cookie_*, localstorage_*, sessionstorage_*, storage_state, set_storage_state |
| Depuração | start/stop de tracing, vídeo e gravação, video_chapter, video_show/hide_actions, highlight, hide_highlight, annotate, resume |
| Outras | mouse_*(x, y), pdf_save, generate_locator, verify_*, get_config |

**Emulação.** `browser_emulate_media` cobre tema, movimento reduzido, cores forçadas e contraste. `browser_resize` muda só largura e altura. DPR, toque, aparelho, idioma, fuso e localização entram na criação do contexto (`--device`, `--mobile`). Persiste porque a conexão fica aberta.

**Leitura.** Árvore em YAML com refs `e12`, e `f1e12` dentro de iframe. A mesma ref serve enquanto o elemento existir. Leitura grande vai para arquivo.

**Esperas.** Depois de cada ação: 500 ms; se navegou, até 10 s pelo load; senão, até 5 s pelas respostas em curso (`packages/playwright-core/src/tools/backend/utils.ts`).

**Conexão CDP.** `connectOverCDP` lê `/json/version/`, com barra final, e precisa do `webSocketDebuggerUrl` do **navegador**, não de uma página. Em seguida usa, em `packages/playwright-core/src/server/chromium/crBrowser.ts`:
1. `Browser.getVersion`;
2. `Target.setAutoAttach` com `flatten` e `waitForDebuggerOnStart`;
3. `Target.getTargetInfo`;
4. `Browser.setDownloadBehavior`, pulado com `noDefaults`.

Em cada página liga Page, Runtime, Network, Log, Inspector e Emulation (`packages/playwright-core/src/server/chromium/crPage.ts`). Página nova usa `Target.createTarget`; contexto novo, `Target.createBrowserContext`.

**Instruções ao agente.** Cada erro ou diálogo aberto diz qual ferramenta o resolve. A skill é `packages/playwright-core/src/tools/skills/playwright-cli/SKILL.md`.

## O que aproveitar no Kikito

### Só a diferença depois de cada ação
- **O que a pessoa ganha:** o agente vê o efeito do clique sem reler a página, e gasta menos.
- **Como fizeram:** comparam a árvore anterior com a nova pela identidade das refs e mostram só o que mudou, com os pais como contexto. `packages/playwright-core/src/tools/backend/snapshotDiff.ts`
- **Detalhe que importa:** exige ref estável por elemento. Há teto de custo na comparação; acima dele, volta a leitura inteira.

### Resposta que conta o estado da aba
- **O que a pessoa ganha:** o agente percebe sozinho que a aba fechou, que abriu outra ou que o console deu erro.
- **Como fizeram:** toda resposta traz abas, endereço, título, status HTTP ruim, contagem de erros, diálogo aberto e downloads. `packages/playwright-core/src/tools/backend/response.ts`
- **Detalhe que importa:** quando a aba atual some sem o agente pedir, o aviso sai na resposta seguinte com o endereço que ela tinha.

### Ação que não trava em diálogo
- **O que a pessoa ganha:** um `confirm()` não deixa o agente parado até o tempo limite.
- **Como fizeram:** a ação corre contra a abertura de diálogo ou de seletor de arquivo; se um deles abrir, a ferramenta volta na hora. `packages/playwright-core/src/tools/backend/tab.ts`
- **Detalhe que importa:** enquanto houver diálogo, as outras ferramentas recusam e apontam a correta.

### Conectar sem mexer no navegador do usuário
- **O que a pessoa ganha:** Playwright conectado ao Kikito não muda a pasta de downloads nem o tema das abas.
- **Como fizeram:** `noDefaults` pula os ajustes no contexto padrão. O MCP já conecta assim. `packages/playwright-core/src/tools/mcp/browserFactory.ts`
- **Detalhe que importa:** a opção existe desde a 1.60. Script antigo ainda altera os downloads.

### Grupo de abas da sessão
- **O que a pessoa ganha:** dá para ver quais abas são de qual agente e ficar com elas depois.
- **Como fizeram:** no modo extensão, o grupo leva nome e cor da sessão, abre em segundo plano (`--background`) e fica cinza quando ela sai. `packages/playwright-core/src/tools/mcp/program.ts`
- **Detalhe que importa:** `--resume-session` só retoma um grupo cinza livre com o mesmo título.

## Ressalvas
- O `page.close()` já foi marcado como não suportado no WebView2 nos testes do próprio Playwright (v1.50.0). O robô desses testes saiu em 2025-12, então não há mais cobertura contínua.
- Relatos nas issues: página nova que aparece primeiro como `other` (19530), iframe de outro site invisível (28577 e 36572) e conexão presa por aba que não responde (42882 e 44052, corrigidas).
- A documentação do WebView2 no Playwright pede pasta de dados separada por teste. O Kikito usa um perfil só.
