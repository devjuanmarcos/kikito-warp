# Navegador para agentes: triagem

130 projetos abertos, com estrelas, último commit e licença lidos da API do GitHub em 2026-12-25. 24 têm ficha, 19 tiveram o código lido sem ficha e 87 foram descartados só pela descrição e pelos dados da API, sem ler o código.

"Último commit" é o do ramo principal. Licença "própria ou não reconhecida" conta como só a ideia. O que decidir a partir daqui está em [funcionalidades.md](funcionalidades.md).

## Navegador próprio, embutido ou modificado

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| citrolabs/ego-lite | 29802 | 2026-12-24 | MIT | navegador feito para dividir o login com vários agentes | código lido | mesmo objetivo do nosso, com espaços por agente |
| [shuttle-browser/shuttle](fichas/shuttle-browser__shuttle.md) | 92 | 2026-12-23 | BSD-3-Clause | Chromium modificado, MCP dentro do navegador, sessões como grupos de abas | **ficha** | dono de aba resolvido no motor |
| [browseros-ai/BrowserOS](fichas/browseros-ai__BrowserOS.md) | 14813 | 2026-12-25 | AGPL-3.0 | Chromium modificado com servidor em Rust para agentes | **ficha** | servidor de ferramentas dentro do navegador |
| lightpanda-io/browser | 43857 | 2026-12-24 | AGPL-3.0 | motor novo em Zig, sem desenhar tela | código lido | sem versão para Windows nativo |
| h4ckf0r0day/obscura | 44062 | 2026-12-23 | Apache-2.0 | motor sem tela em Rust | código lido | candidato a segundo navegador, leve |
| [lexmount/moli](fichas/lexmount__moli.md) | 25567 | 2026-12-25 | Apache-2.0 | motor sem tela em Rust, projeto chinês | **ficha** | candidato a segundo navegador, leve |
| [zephium-browser/Zephium](fichas/zephium-browser__Zephium.md) | 1428 | 2026-12-24 | MPL-2.0 | navegador em Rust para pessoa e agentes | **ficha** | como embute a página e a expõe |
| tauri-apps/wry | 5112 | 2026-12-22 | Apache-2.0 | biblioteca Rust sobre WebView2 | código lido | perfil, foco e janela no WebView2 |
| mindattic/Auto.WebNav | 0 | 2026-12-23 | MIT | camada de automação para WebView2 | código lido | um dos poucos com WebView2 e CDP juntos |
| MicrosoftEdge/WebView2Feedback | 529 | 2026-12-14 | nenhuma | registro oficial de problemas do WebView2 | descartado | fonte de consulta; não é código a adaptar |
| MicrosoftEdge/WebView2Samples | 1040 | 2026-12-09 | nenhuma | exemplos oficiais do WebView2 | descartado | fonte de consulta; já temos o que ele mostra |
| MicrosoftEdge/WebView2Browser | 478 | 2023-07-31 | própria ou não reconhecida | navegador de exemplo sobre WebView2 | descartado | parado desde 2023 |
| chromiumembedded/cef | 4962 | 2026-12-16 | própria ou não reconhecida | Chromium embutido como biblioteca | descartado | trocar de motor obriga a distribuir e atualizar o Chromium por nossa conta |
| cefsharp/CefSharp | 10262 | 2026-12-20 | própria ou não reconhecida | CEF para .NET | descartado | outra linguagem, mesmo custo do CEF |
| electron/electron | 124636 | 2026-12-21 | MIT | aplicação inteira sobre Chromium | descartado | não cabe numa aplicação nativa em Rust |
| blackboardsh/electrobun | 13170 | 2026-12-24 | MIT | aplicações leves sobre a webview do sistema | descartado | não trata de agentes |
| microsoft/playwright | 103418 | 2026-12-24 | Apache-2.0 | motor de testes e base do MCP oficial | descartado | já coberto pela ficha do playwright-mcp; lido de novo pelo playwright-cli |
| puppeteer/puppeteer | 95997 | 2026-12-25 | Apache-2.0 | biblioteca CDP em JavaScript | descartado | referência conhecida; nada novo para agentes |
| 1901/cdp-inspector | 0 | 2026-12-23 | MIT | inspetor CDP para Electron e WebView2 no Windows | descartado | projeto novo, sem uso; o DevTools já cobre |
| dsbissett/office-addin-mcp | 4 | 2026-12-18 | nenhuma | WebView2 do Office por CDP | descartado | só Excel e sem licença |

## Controle por agentes: linha de comando, MCP e extensão

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| [microsoft/playwright-mcp](fichas/microsoft__playwright-mcp.md) | 41454 | 2026-12-23 | Apache-2.0 | MCP oficial do Playwright | **ficha** | ficha anterior |
| [ChromeDevTools/chrome-devtools-mcp](fichas/ChromeDevTools__chrome-devtools-mcp.md) | 64701 | 2026-12-25 | BSD-3-Clause | MCP oficial do Chrome | **ficha** | ficha anterior |
| [vercel-labs/agent-browser](fichas/vercel-labs__agent-browser.md) | 56825 | 2026-12-24 | Apache-2.0 | linha de comando em Rust com CDP | **ficha** | ficha anterior |
| [SawyerHood/dev-browser](fichas/SawyerHood__dev-browser.md) | 6794 | 2026-11-03 | MIT | páginas com nome em processo de fundo | **ficha** | ficha anterior |
| [browser-use/browser-use](fichas/browser-use__browser-use.md) | 124331 | 2026-12-25 | MIT | agente em Python com dono de aba | **ficha** | ficha anterior |
| microsoft/playwright-cli | 16208 | 2026-12-21 | Apache-2.0 | linha de comando oficial, estado em arquivo em vez de resposta longa | código lido | menos texto por passo |
| [Tencent/BrowserSkill](fichas/Tencent__BrowserSkill.md) | 11237 | 2026-12-24 | MIT | extensão e linha de comando no Chrome real, projeto chinês | **ficha** | agir sem atrapalhar a pessoa |
| [remorses/playwriter](fichas/remorses__playwriter.md) | 4215 | 2026-12-24 | MIT | extensão que retransmite CDP ao Playwright | **ficha** | modelo para o endereço por agente |
| [browser-use/browser-harness](fichas/browser-use__browser-harness.md) | 19580 | 2026-12-25 | MIT | Chrome real para Claude Code e Codex | **ficha** | CDP fino, com o agente escrevendo o resto |
| captivus/chrome-agent | 320 | 2026-12-24 | MIT | vários agentes e pessoas num navegador só | código lido | divisão de abas sem servidor central |
| keon/browser-control | 3166 | 2026-12-17 | MIT | linha de comando pequena em Rust | código lido | mesma linguagem, foco em rapidez |
| [sderosiaux/chrome-agent](fichas/sderosiaux__chrome-agent.md) | 101 | 2026-10-12 | MIT | linha de comando em Rust que confere o efeito da ação | **ficha** | resposta com o que mudou e tarefa compilada |
| Tthanh2k6/turbo-browser-mcp | 163 | 2026-12-15 | MIT | MCP com lotes e leitura por diferença | código lido | menos idas e vindas |
| dondai44423/bladebro | 578 | 2026-12-24 | Apache-2.0 | MCP em Rust com poucas ferramentas | código lido | economia de texto |
| [nhrbuilds/flashbrowse](fichas/nhrbuilds__flashbrowse.md) | 127 | 2026-12-24 | Apache-2.0 | MCP em Rust com árvore de acessibilidade comprimida | **ficha** | formato compacto da página |
| hangwin/mcp-chrome | 12602 | 2026-01-06 | MIT | MCP por extensão do Chrome, projeto chinês | descartado | parado desde janeiro de 2026; extensão não roda no nosso caso |
| BrowserMCP/mcp | 7547 | 2026-12-24 | Apache-2.0 | MCP por extensão | descartado | depende da extensão no Chrome da pessoa |
| epiral/bb-browser | 6261 | 2026-05-29 | MIT | usa o login da pessoa como API, projeto chinês | descartado | foco em raspar sites, não em testar; sem commit desde maio de 2026 |
| eze-is/web-access | 9576 | 2026-10-14 | nenhuma | instruções de acesso à web para agentes, projeto chinês | descartado | sem licença; é texto de skill |
| executeautomation/mcp-playwright | 5684 | 2025-12-13 | MIT | MCP da comunidade sobre Playwright | descartado | superado pelo oficial; parado há um ano |
| AgentDeskAI/browser-tools-mcp | 7349 | 2026-10-27 | MIT | console e rede levados ao editor | descartado | já temos console e rede |
| browserbase/mcp-server-browserbase | 3396 | 2026-07-20 | Apache-2.0 | MCP para nuvem paga | descartado | arquivado |
| mozilla/firefox-mcp | 703 | 2026-12-14 | própria ou não reconhecida | MCP oficial do Firefox | descartado | outro motor; licença própria |
| anomalyco/browse | 1633 | 2026-12-25 | MIT | MCP e extensão no navegador real | descartado | sobrepõe playwriter e BrowserSkill |
| iFurySt/open-browser-use | 454 | 2026-11-03 | MIT | extensão e bibliotecas no Chrome real | descartado | sobrepõe playwriter |
| szymdzum/browser-debugger-cli | 190 | 2026-11-26 | MIT | CDP em comandos curtos | descartado | já temos `browser_cdp` |
| kasonye/browser-pilot | 169 | 2026-12-18 | MIT | MCP com CDP direto para testes | descartado | sobrepõe agent-browser |
| idan-rubin/browserclaw | 83 | 2026-12-24 | MIT | leitura com ref, sem seletor | descartado | sobrepõe playwright-mcp |
| justrach/kuri | 373 | 2026-10-09 | própria ou não reconhecida | controle por CDP em Zig | descartado | licença própria; formato já coberto pelo flashbrowse |
| TencentCloud/octop-browser | 91 | 2026-12-01 | MIT | CDP direto em Python, projeto chinês | descartado | pequeno; mesma linha do browser-harness |
| sleepinginsummer/agent-browser-cli | 649 | 2026-12-20 | própria ou não reconhecida | linha de comando em Rust, projeto chinês | descartado | licença própria; foco em Chrome da pessoa |
| Azheyc/agent-browser-mcp | 243 | 2026-04-15 | MIT | MCP em Python no Chrome real, projeto chinês | descartado | parado desde abril de 2026 |
| ctoldigital/axuse | 822 | 2026-12-10 | própria ou não reconhecida | acessibilidade para navegador e computador | descartado | licença própria |
| LvcidPsyche/auto-browser | 931 | 2026-12-19 | MIT | MCP com pessoa no circuito | descartado | já temos `browser_show` |
| agentrhq/webcmd | 2820 | 2026-10-20 | Apache-2.0 | navegador que aprende comandos | descartado | ideia coberta pelo OpenCLI |
| tsaijamey/frago | 117 | 2026-12-24 | MIT | receitas sobre CDP | descartado | ideia coberta pelo OpenCLI |
| mediar-ai/terminator | 1683 | 2026-06-02 | MIT | automação de programas do Windows | descartado | fora do navegador |
| trycua/cua | 37081 | 2026-12-25 | MIT | máquinas isoladas para agentes | descartado | fora do navegador |
| simular-ai/Agent-S | 13338 | 2026-12-25 | Apache-2.0 | agente que usa o computador pela tela | descartado | fora do navegador |

## Agentes que navegam sozinhos

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| [browserbase/stagehand](fichas/browserbase__stagehand.md) | 26419 | 2026-12-24 | MIT | motor CDP próprio com IA | **ficha** | ficha anterior |
| alibaba/page-agent | 29814 | 2026-11-18 | MIT | agente dentro da própria página, projeto chinês | código lido | formato de página em texto para LLM |
| Skyvern-AI/skyvern | 23755 | 2026-12-25 | AGPL-3.0 | fluxos com visão e LLM | descartado | AGPL; o agente já é o Claude no terminal |
| nanobrowser/nanobrowser | 14660 | 2026-12-04 | Apache-2.0 | agente em extensão do Chrome | descartado | depende de extensão |
| microsoft/magentic-ui | 10144 | 2026-11-16 | MIT | agente experimental com pessoa no circuito | descartado | o agente já é o Claude no terminal |
| magnitudedev/browser-agent | 4173 | 2026-02-08 | Apache-2.0 | agente por visão | descartado | parado desde fevereiro de 2026 |
| hyperbrowserai/HyperAgent | 1649 | 2026-05-11 | própria ou não reconhecida | Playwright com IA | descartado | parado desde maio de 2026; licença própria |
| nottelabs/notte | 2148 | 2026-12-25 | própria ou não reconhecida | nuvem e agente | descartado | licença própria; foco em nuvem |
| bytedance/UI-TARS-desktop | 39602 | 2026-10-09 | Apache-2.0 | modelo de visão no computador, projeto chinês | descartado | arquivado |
| lmnr-ai/index | 2439 | 2025-06-05 | Apache-2.0 | agente de navegador | descartado | arquivado |
| browserable/browserable | 1226 | 2025-08-27 | MIT | agente hospedado | descartado | parado desde agosto de 2025 |
| ntegrals/openbrowser | 9617 | 2026-03-30 | MIT | agente autônomo | descartado | parado desde março de 2026 |
| AIPexStudio/AIPex | 1297 | 2026-12-19 | MIT | agente em extensão | descartado | depende de extensão |
| browser-use/web-ui | 16706 | 2026-11-30 | MIT | tela para o browser-use | descartado | só interface |
| platonai/Browser4 | 1211 | 2026-12-23 | Apache-2.0 | extração em massa, em Kotlin | descartado | foco em raspagem |
| ServiceNow/BrowserGym | 1466 | 2026-12-18 | própria ou não reconhecida | ambiente de avaliação de agentes | descartado | é benchmark, parte da outra sessão |

## Testes, gravação e repetição

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| [web-infra-dev/midscene](fichas/web-infra-dev__midscene.md) | 16081 | 2026-12-25 | MIT | testes em linguagem natural com cache, projeto chinês | **ficha** | cache de plano e de localização |
| browser-use/workflow-use | 4283 | 2026-11-30 | AGPL-3.0 | grava e repete fluxos | código lido | formato do passo gravado |
| [bug0inc/qa-agent](fichas/bug0inc__qa-agent.md) | 1362 | 2026-09-25 | própria ou não reconhecida | Playwright com cache e conserto | **ficha** | quando o passo guardado deixa de servir |
| antiwork/shortest | 5713 | 2026-11-29 | MIT | testes em linguagem natural | código lido | cache por teste |
| [jackwener/OpenCLI](fichas/jackwener__OpenCLI.md) | 33807 | 2026-12-23 | Apache-2.0 | site vira comando de terminal, projeto chinês | **ficha** | repetição sem LLM em escala |
| thomasdondorf/puppeteer-cluster | 3516 | 2025-11-13 | MIT | fila de páginas em paralelo | código lido | limite de simultâneos e recuperação de queda |
| NaiboWang/EasySpider | 44864 | 2026-12-21 | AGPL-3.0 | gravação visual de raspagem, projeto chinês | descartado | AGPL; foco em raspagem |
| AutomaApp/automa | 21744 | 2026-02-11 | própria ou não reconhecida | blocos de automação em extensão | descartado | parado desde fevereiro de 2026; licença própria |
| getmaxun/maxun | 18682 | 2026-12-21 | AGPL-3.0 | gravação visual de extração | descartado | AGPL; foco em raspagem |
| browserwing/browserwing | 1426 | 2026-08-08 | MIT | gravação que vira comando MCP | descartado | ideia coberta pelo workflow-use |
| OTA-Tech-AI/web-agent-protocol | 508 | 2025-06-03 | MIT | grava e repete por MCP | descartado | parado desde junho de 2025 |
| rrweb-io/rrweb | 20580 | 2026-12-25 | MIT | grava a página como eventos | descartado | útil só para vídeo de sessão; captura já atende |
| alumnium-hq/alumnium | 1031 | 2026-12-18 | MIT | verificações em linguagem natural | descartado | o próprio Claude verifica |
| vostride/agent-qa | 847 | 2026-12-24 | própria ou não reconhecida | testes com memória | descartado | licença própria |
| test-zeus-ai/testzeus-hercules | 1297 | 2026-12-22 | Apache-2.0 | testes em Gherkin por agente | descartado | o próprio Claude escreve o teste |
| testomatio/explorbot | 125 | 2026-12-23 | própria ou não reconhecida | teste exploratório | descartado | licença própria |
| lucgagan/auto-playwright | 845 | 2025-07-08 | MIT | passo do Playwright por LLM | descartado | parado desde julho de 2025 |
| gemini-testing/testplane | 833 | 2026-12-21 | MIT | testes com comparação visual | descartado | foco em equipe com nuvem de navegadores |
| argos-ci/argos | 684 | 2026-12-25 | MIT | comparação visual de telas | descartado | serviço para equipes |
| refreshdotdev/web-eval-agent | 1230 | 2025-11-22 | Apache-2.0 | avaliação de site por agente | descartado | arquivado |
| MarketSquare/robotframework-browser | 675 | 2026-12-25 | Apache-2.0 | Playwright no Robot Framework | descartado | outra linguagem de testes |
| g1879/DrissionPage | 12616 | 2026-12-24 | própria ou não reconhecida | automação em Python, projeto chinês | descartado | licença própria; foco em raspagem |

## Paralelismo e nuvem

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| steel-dev/steel-browser | 8153 | 2026-12-22 | Apache-2.0 | serviço de navegador com sessões | código lido | vida da sessão |
| browserless/browserless | 14061 | 2026-12-25 | própria ou não reconhecida | navegadores em Docker com fila | código lido | limite, fila e tempo máximo; licença própria |
| [kernel/kernel-images](fichas/kernel__kernel-images.md) | 1204 | 2026-12-23 | Apache-2.0 | imagens de navegador para nuvem | **ficha** | sessão que hiberna e volta |
| apify/crawlee | 26841 | 2026-12-25 | Apache-2.0 | raspagem com paralelismo automático | descartado | ajuste por memória é boa ideia, mas o foco é raspagem |
| SeleniumHQ/docker-selenium | 8663 | 2026-12-14 | própria ou não reconhecida | grade de navegadores em Docker | descartado | pesado para uma máquina só |
| aerokube/moon | 280 | 2026-11-03 | Apache-2.0 | grade em Kubernetes | descartado | para servidor, não para uma máquina só |
| aerokube/selenoid | 2650 | 2024-12-17 | Apache-2.0 | grade em Docker | descartado | arquivado |
| agent-infra/sandbox | 6508 | 2026-12-15 | Apache-2.0 | contêiner com navegador, terminal e arquivos, projeto chinês | descartado | exige Docker para o que o Kikito já tem |
| mattsse/chromiumoxide | 1461 | 2026-04-03 | Apache-2.0 | biblioteca CDP em Rust | descartado | o cliente próprio é pequeno; pode voltar se a conexão única crescer; sem commit desde abril de 2026 |
| rust-headless-chrome/rust-headless-chrome | 2970 | 2026-06-11 | MIT | biblioteca CDP em Rust | descartado | o cliente próprio já atende |

## Navegador que evita detecção

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| CloakHQ/CloakBrowser | 36356 | 2026-12-23 | MIT | Chromium que esconde automação | descartado | driblar bloqueio não é nosso objetivo |
| daijro/camoucat | 15137 | 2026-12-24 | MPL-2.0 | Firefox que esconde automação | descartado | idem |
| jo-inc/camofox-browser | 12835 | 2026-11-10 | MIT | servidor sobre Firefox modificado | descartado | idem |
| Kaliiiiiiiiii-Vinyzu/patchright | 5531 | 2026-12-17 | Apache-2.0 | Playwright que esconde automação | descartado | idem |
| autoscrape-labs/pydoll | 7188 | 2026-12-16 | MIT | CDP em Python com gestos humanos | descartado | idem |

## Seleção de elemento na página

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| [responsively-org/responsively-app](fichas/responsively-org__responsively-app.md) | 25659 | 2026-12-22 | AGPL-3.0 | vários tamanhos lado a lado | **ficha** | ficha anterior |
| [aidenybai/react-grab](fichas/aidenybai__react-grab.md) | 7793 | 2026-12-11 | MIT | aponta o elemento e copia o contexto para o agente | **ficha** | o que copiar e como achar o componente |
| benjitaylor/agentation | 5739 | 2026-12-05 | própria ou não reconhecida | comentários na página que viram texto para o agente | código lido | vários elementos com comentário; licença própria |
| [stagewise-io/stagewise](fichas/stagewise-io__stagewise.md) | 6839 | 2026-11-27 | AGPL-3.0 | ambiente com navegador e agentes | **ficha** | AGPL; só a ideia |
| zh-lx/code-inspector | 3056 | 2026-12-12 | MIT | clique abre o arquivo no editor, projeto chinês | código lido | arquivo e linha por plugin de build |
| [infi-pc/locatorjs](fichas/infi-pc__locatorjs.md) | 1826 | 2026-11-01 | MIT | clique abre o componente no editor | **ficha** | acha a origem sem plugin em React antigo |
| [onlook-dev/onlook](fichas/onlook-dev__onlook.md) | 28669 | 2026-12-23 | Apache-2.0 | edição visual de páginas React | **ficha** | ligação entre elemento e código |
| tomasz-tomczyk/crit | 1456 | 2026-12-24 | MIT | revisão de páginas e diffs que volta ao agente | código lido | entrega do comentário ao terminal |
| ericclemmons/click-to-component | 2347 | 2025-09-23 | MIT | clique abre o componente | descartado | parado desde 2025; coberto pelo locatorjs |
| zthxxx/react-dev-inspector | 1317 | 2025-01-05 | MIT | clique abre o componente | descartado | código parado desde janeiro de 2025; exige plugin |
| webfansplz/vite-plugin-vue-inspector | 809 | 2026-06-08 | MIT | clique abre o componente Vue | descartado | exige plugin; coberto pelo code-inspector |

## Brasil

| Repositório | Estrelas | Último commit | Licença | Abordagem | Situação | Por quê |
|---|---|---|---|---|---|---|
| Axidesk/Axio-Coder | 2 | 2026-12-24 | AGPL-3.0 | IDE com agente e navegador embutido | descartado | AGPL e muito novo; ideia próxima da nossa |
| broto-chat/broto.chat | 2 | 2026-12-25 | AGPL-3.0 | gerenciador local de agentes | descartado | AGPL; navegador não é o centro |
| Garbiati/agente-qa-ia | 0 | 2026-12-13 | MIT | agente que valida critérios no navegador com evidência | descartado | novo; boa ideia de relatório por critério |
| ruggieroromulo/browser-mcp | 1 | 2026-07-27 | MIT | MCP simples sobre o Chrome instalado | descartado | sobrepõe os oficiais |
| leonardopadilha/playwright-ai-test-generator | 2 | 2026-05-12 | nenhuma | gera testes a partir de capturas | descartado | sem licença; o Claude já faz |
| nubler-hq/forseti-ai-agent | 0 | 2025-12-12 | nenhuma | agente em extensão com Gemini | descartado | sem licença e parado há um ano |
| inematds/agent-browser | 1 | 2026-07-15 | Apache-2.0 | cópia do agent-browser | descartado | sem mudança que interesse |
