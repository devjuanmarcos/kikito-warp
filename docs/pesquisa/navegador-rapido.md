# Navegador rápido para agentes: pesquisa e decisão

Data: 25/12/2026. Pesquisa e leitura de código. **Nada foi executado nem medido no Kikito.**

## Decisão

**Adotar o híbrido (opção b).**

- **WebView2 continua** no painel que o usuário vê: navegar, fazer login, acompanhar.
- **O Edge já instalado, sem janela**, faz os testes em massa. O Kikito abre um só, o mantém aberto e dá a cada agente os próprios contextos isolados.
- **O agente manda um roteiro inteiro por chamada.** Sem isso, nenhum navegador chega a centenas de abas por minuto.

Três motivos:

1. **O maior limite é a conversa com o modelo.** Num teste publicado, cada passo gastou de 2,2 a 6,3 s só de modelo ([Fireworks](https://fireworks.ai/blog/agent-execution-tax-browser-agent-benchmark), conta nossa). Com uma chamada por passo, um agente faz de 10 a 27 passos por minuto, no máximo. As centenas de abas que o usuário vê com o Playwright só podem vir de scripts.
2. **O WebView2 cria cada aba na thread da interface** e não oferece modo sem janela com suporte.
3. **O Edge sem janela não aumenta o instalador** e usa o modelo do Playwright: um navegador, muitos contextos.

O MCP paralelo e o proxy por agente, em curso em outra sessão, **não se perdem**: servem aos dois navegadores.

Trocar tudo por CEF não se justifica agora. As condições para rever isso estão no fim da seção 5.

### Como ler as marcas

| Marca | Sentido |
|---|---|
| **[Medido]** | Alguém mediu e publicou. Vale para a máquina dele. |
| **[Fornecedor]** | Medido ou afirmado por quem vende o produto. |
| **[Doc]** | Documentação oficial. |
| **[Código]** | Lido no código-fonte público, ramo principal. O Edge é fechado e pode diferir. |
| **[Relato]** | Um usuário relatou; o fabricante não confirmou. |
| **[Kikito]** | Lido no nosso código, no commit `bf4209f76`. |
| **[Opinião]** | Conclusão nossa. |
| **[Não confirmado]** | Falta prova. |

## 1. O que torna o Playwright rápido

**Um navegador aberto, muitos contextos**

- Um contexto equivale a um perfil anônimo, com cookies e armazenamento próprios. O Playwright os chama de rápidos e baratos, sem dar números. **[Doc]** ([Playwright](https://playwright.dev/docs/browser-contexts))
- Por baixo são quatro comandos: `Target.createBrowserContext`, `createTarget`, `closeTarget` e `disposeBrowserContext`. **[Código]** ([crBrowser.ts](https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/src/server/chromium/crBrowser.ts))
- Criar um contexto levou 278 ms (mediana) e destruir, 7,9 ms. É um Chromium modificado, num Mac M4 Max. **[Fornecedor]** ([BotBrowser](https://raw.githubusercontent.com/botswin/BotBrowser/main/BENCHMARK.md))
- **[Não confirmado]** Não achamos medição confiável de abertura do navegador, contexto e página no Chromium comum.

**Uma conexão que não fecha**

- O Playwright usa uma conexão só e separa as páginas por `sessionId`. **[Código]** (mesmo arquivo)
- Um teste achou cerca de 4 ms por comando numa conexão aberta e cerca de 210 ms abrindo um processo por comando. O método é mal descrito. **[Medido, fraco]** ([dev.to](https://dev.to/stevez/how-fast-can-browser-automation-be-we-benchmarked-3-approaches-54n5))

**Espera por condição, não por tempo**

- O clique espera o elemento ficar visível, parado, habilitado e livre. "Parado" significa a mesma posição em dois quadros seguidos. **[Doc]** ([Playwright](https://playwright.dev/docs/actionability))
- `networkidle` exige 500 ms de silêncio na rede e é desaconselhado. **[Doc]** ([Playwright](https://playwright.dev/docs/api/class-page))

**Paralelismo**

- O padrão é metade dos núcleos lógicos. Cada worker abre o próprio navegador e o reaproveita. **[Doc]** ([workers](https://playwright.dev/docs/api/class-testconfig), [paralelismo](https://playwright.dev/docs/test-parallel))
- 16 páginas reais levaram 42 s em fila e 17 s com 8 ao mesmo tempo. O gasto de CPU quase não mudou. **[Medido]** ([Bright Data](https://brightdata.com/blog/comparison/lightpanda-vs-playwright-and-headless-chrome))
- Conta nossa sobre esse teste: cerca de 1,25 s de CPU por página. Assim, 100 páginas por minuto ocupam perto de 2 núcleos, e 300, perto de 6. Páginas locais e leves devem custar menos. **[Opinião]**

**Memória**

- Cada página simultânea a mais somou cerca de 69 MB, num navegador só (*headless shell*). **[Medido]** (mesma fonte)
- De 1 para 50 perfis, cada contexto somou cerca de 297 MB, e cada navegador separado, cerca de 493 MB. **[Fornecedor, conta nossa]** ([BotBrowser](https://raw.githubusercontent.com/botswin/BotBrowser/main/BENCHMARK.md))
- Os dois números divergem muito. Por isso o limite de abas tem de sair de medição na nossa máquina.
- Navegadores abertos por horas acumulam memória. A fonte é de 2018. **[Fornecedor]** ([Browserless](https://www.browserless.io/blog/observations-running-headless-browser))

**Os dois modos sem janela**

| | *Headless shell* (antigo) | Novo (`--headless`) |
|---|---|---|
| Onde está | Binário separado | Dentro do Chrome e do Edge instalados |
| Fidelidade | Menor | É o navegador real |
| Velocidade | Um pouco melhor, sem números publicados | "Um pouco mais lento em média" |
| Fonte | [Chrome](https://developer.chrome.com/blog/chrome-headless-shell) | [Playwright](https://github.com/microsoft/playwright/issues/33566) |

O modo antigo saiu do Chrome na versão 132. **[Doc]** ([Chrome](https://developer.chrome.com/blog/removing-headless-old-from-chrome)) Quem usa o Edge instalado fica com o modo novo.

## 2. O que trava no WebView2

**A criação disputa a thread da interface**

- Toda chamada e toda resposta passam por uma única thread de interface. **[Doc]** ([Microsoft](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/threading-model))
- Criar um controller a frio levou 420 ms com o perfil padrão e 5,4 s com um perfil nomeado. É uma máquina só. **[Relato]** ([#5557](https://github.com/MicrosoftEdge/WebView2Feedback/issues/5557))
- **[Não confirmado]** Não há número publicado com o navegador já quente nem de criação em massa.
- A Microsoft sugere reaproveitar um WebView2, navegando nele, em vez de recriá-lo. **[Doc]** ([desempenho](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance))

**Fechar uma aba pode derrubar outra**

- Um usuário fechou um controller e, cerca de 28 ms depois, o Playwright perdeu **outra** página, que seguia viva. O caso é igual ao nosso: um ambiente e uma porta. Está aberto. **[Relato]** ([#5588](https://github.com/MicrosoftEdge/WebView2Feedback/issues/5588))
- É o maior risco para muitos agentes no WebView2. Precisa ser reproduzido aqui.

**Playwright pela metade**

- `newPage()` e `newContext()` dependem de o programa hospedeiro atender aos comandos. No Chromium base, os dois métodos devolvem nulo. **[Código]** ([Chromium](https://raw.githubusercontent.com/chromium/chromium/main/content/public/browser/devtools_manager_delegate.cc))
- **[Não confirmado]** Não achamos prova do que o WebView2 responde. Até testar, quem cria aba é o Kikito.
- O guia oficial usa a página existente e, em paralelo, uma pasta de dados e uma porta por worker. **[Doc]** ([Playwright](https://playwright.dev/docs/webview2))
- `connectOverCDP` tem fidelidade "significativamente menor" que a conexão própria do Playwright. **[Doc]** ([Playwright](https://playwright.dev/docs/api/class-browsertype))

**Isolamento e descarte**

- Perfis separam cookies dentro do mesmo processo do navegador. São o mais perto de um contexto. **[Doc]** ([perfis](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/multi-profile-support))
- A pasta de um perfil apagado só some quando o navegador fecha. Criar e apagar perfis em massa acumula lixo. **[Doc]** ([Profile.Delete](https://learn.microsoft.com/en-us/dotnet/api/microsoft.web.webview2.core.corewebview2profile.delete))
- Outra pasta de dados isola melhor, mas abre outro grupo de processos. **[Doc]** ([processos](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model))

**Abas fora da tela**

- Com `IsVisible=false`, a página não é desenhada e o Chromium reduz o ritmo dela. **[Doc]** ([controller](https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller))
- O Kikito já contorna isso: `run_off_screen` mantém a página ativa e tira só o visual da tela. O custo é desenhar cada aba. **[Kikito]** (`crates/warpui/src/windowing/winit/browser.rs`)
- Desenho fora da tela é pedido aberto desde 2020. **[Relato]** ([#547](https://github.com/MicrosoftEdge/WebView2Feedback/issues/547)) O uso sem janela não tem suporte oficial. **[Relato, resposta da Microsoft]** ([#3458](https://github.com/MicrosoftEdge/WebView2Feedback/issues/3458))

**A porta de depuração**

- A Microsoft pede para não usar esse tipo de opção em produção, porque pode mudar a qualquer momento. **[Doc]** ([opções](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/webview-features-flags))
- Quem acessa a porta alcança todas as abas daquele navegador, inclusive as logadas do usuário. **[Opinião]**

### O que o nosso código soma

Lido em `crates/kikito_browser/src`. **[Kikito]**

| Ponto | Hoje | Efeito |
|---|---|---|
| Pedidos MCP | Um por vez (`mcp.rs`, `serve`) | Um `browser_wait` segura os outros |
| Conexão | Cada chamada consulta a porta, lista as páginas e abre outra conexão (`browser.rs`, `find_session`) | Custo repetido em todo passo |
| Abrir | Consulta a cada 200 ms (`pages.rs`), depois pausa fixa de 200 ms (`wait_until_loaded`) | Pelo menos 200 ms parados; 400 ms se a página não vier na primeira consulta |
| Fechar | Pausa de 250 ms antes da primeira conferência (`close_page`) | Pelo menos 250 ms parados |

Abrir e fechar gastam de **450 a 650 ms só em pausas**. Em fila, o teto fica entre 92 e 133 abas por minuto, antes de qualquer trabalho real. É conta, não medição. Isso se corrige sem trocar de navegador.

## 3. Quanto é navegador e quanto é modelo

Não há um número único. Depende do modelo e do site.

| Estudo | Modelo | Navegador ou ambiente |
|---|---|---|
| [Agent JIT](https://arxiv.org/html/2605.21470v1), Browser-Use, 5 sistemas web **[Medido]** | 73% | O restante |
| [Skim](https://arxiv.org/html/2605.16565v2), sites reais **[Medido]** | 4,7 s por passo | 6,6 s por passo |
| [Fireworks](https://fireworks.ai/blog/agent-execution-tax-browser-agent-benchmark), 60 tarefas **[Fornecedor]** | 38% a 61% | 39% a 62% |
| [OSWorld-Human](https://arxiv.org/html/2506.16042), área de trabalho **[Medido]** | 87% a 97% | 1% a 3% |

- **[Opinião]** O "tempo de navegador" em sites reais deve ser carga de página e espera. Um comando local leva dezenas de milissegundos. **[Fornecedor]** ([dev-browser](https://raw.githubusercontent.com/SawyerHood/dev-browser/HEAD/README.md))
- Se o modelo é 73% do tempo, um navegador instantâneo só acelera 1,37 vez. Tirar passos acelera os dois lados.
- **[Não confirmado]** Não achamos medição de um agente de código testando um site local num navegador embutido.

### Técnicas, da maior para a menor

| Técnica | Ganho publicado | Cuidado |
|---|---|---|
| **Vários passos numa chamada** | Formulário de 28 campos: 245 s para 104,5 s; 38 chamadas para 10 **[Medido, um caso]** ([artigo](https://arxiv.org/html/2511.19477v1)) | Parar no primeiro erro e dizer onde parou |
| **Plano em código** | 10,4 vezes mais rápido que o Browser-Use **[Medido]** ([Agent JIT](https://arxiv.org/html/2605.21470v1)) | Exige preparo de 25 a 90 min |
| **Repetir passos gravados** | 279 s para 120 s **[Fornecedor]** ([Skyvern](https://skyvern.com/blog/asking-ai-to-build-scrapers-should-be-easy-right)) | Conferir o elemento; se mudou, voltar ao modelo |
| **Resposta enxuta** | 2,2 vezes mais rápido por passo, mas manteve só 84% dos acertos **[Medido]** ([artigo](https://arxiv.org/html/2605.29397v2)) | Cortar demais faz errar |
| **Texto no lugar da captura** | Cada captura soma cerca de 0,8 s **[Fornecedor]** ([Browser Use](https://browser-use.com/posts/speed-matters)) | Árvore de página grande também pesa |
| **Só o que mudou** | Sem medição publicada. O Playwright MCP informa mudanças desde a v0.0.87 ([versões](https://github.com/microsoft/playwright-mcp/releases)) | Medir antes de prometer |
| **Tarefas em paralelo** | Mais acertos, porém tarefas curtas ficaram **mais lentas**: 157 s para 166 s **[Medido]** ([Agent JIT](https://arxiv.org/html/2605.21470v1)) | Usar só em partes independentes |

Agir pelo número do elemento, e não pela posição na tela, também evita erros. Trocar números por coordenadas derrubou o acerto em 0,147 e 0,280 (escala de 0 a 1). **[Medido]** ([NeurIPS 2026](https://neurips.cc/virtual/2026/158008)) O Kikito já usa números (`ref`).

**Segurança:** uma página pode tentar dar ordens ao agente. A Anthropic trata até 1% de sucesso nesses ataques como risco relevante. **[Fornecedor]** ([Anthropic](https://www.anthropic.com/research/prompt-injection-defenses)) Roteiros longos têm menos pontos de conferência. Por isso o navegador de testes nasce **sem os logins do usuário**.

## 4. Opções comparadas

As notas de velocidade, esforço e risco são **[Opinião]**, apoiadas nas fontes. Ninguém publicou abas por minuto para esses motores embutidos.

| Opção | Velocidade em massa | Memória | Login do usuário | Ver na tela | Instalador | Esforço | Risco |
|---|---|---|---|---|---|---|---|
| **(a) Só WebView2**, MCP paralelo e proxy | Média: a criação disputa a interface | Uma página ativa por aba | Pronto | Pronto | +0 | Médio | Médio: #5588 e porta em produção |
| **(b) WebView2 + Edge sem janela** | **Alta** | Um navegador a mais | À parte; cópia só a pedido | Transmissão ou "abrir cópia" | **+0** | Médio | **Médio: política da empresa, proxy** |
| **(b2) Igual, com *headless shell* baixado** | Alta, talvez a maior | Provavelmente menor | Igual a (b) | Igual a (b) | +0; [130 MB](https://storage.googleapis.com/chrome-for-testing-public/159.0.8154.112/win64/chrome-headless-shell-win64.zip) no primeiro uso | Médio, mais atualizações | Médio: menos fiel |
| **(c) CEF** | Provavelmente alta, não medida | Parecida com Chromium | Google bloqueia por regra | Dentro da nossa interface | [+132 a 181 MB](https://cef-builds.spotifycdn.com/index.json) comprimidos | Alto | Alto: correções constantes |
| **(d) Chromium próprio** | Alta | Parecida com Chromium | Depende de nós | Depende de nós | Provavelmente como o CEF ou maior | Muito alto | Muito alto |
| **(e1) Playwright com o navegador dele** | Alta, já funciona | Um navegador por worker | Não | Não | +0 | Nenhum | Baixo, mas sem teto nem visão geral |
| **(e2) Motores leves** | Alta em leitura | Baixa | Não | Não | Obscura: [73 MB](https://github.com/h4ckf0r0day/obscura/releases/tag/v0.2.9) | Médio | Alto para teste visual |

### Por que não as outras

**CEF**

- Tem ligação ativa com Rust ([cef-rs](https://github.com/tauri-apps/cef-rs)) e entrega o quadro à placa de vídeo. É a melhor saída se um dia tudo precisar de um motor só. **[Opinião]**
- Só a série 156 teve 13 versões estáveis entre 22/10 e 14/12/2026. Cada uma viraria atualização nossa. **[Medido]** ([índice](https://cef-builds.spotifycdn.com/index.json))
- Na pintura acelerada, os quadros passam por uma thread que serve todos os navegadores. A correção está proposta. **[Relato]** ([#4357](https://github.com/chromiumembedded/cef/issues/4357))
- Contextos em memória criados pela API do CEF ficam fora de alguns comandos do DevTools. **[Relato]** ([#4379](https://github.com/chromiumembedded/cef/issues/4379))
- Vem sem H.264 e AAC. **[Relato]** ([#3559](https://github.com/chromiumembedded/cef/issues/3559))
- O Google proíbe login em navegadores embutidos, e cita o CEF. **[Doc, 2020]** ([Google](https://developers.googleblog.com/en/guidance-to-developers-affected-by-our-effort-to-block-less-secure-browsers-and-applications/)) **[Não confirmado]** como isso é aplicado hoje.

**Chromium próprio**

- Pede ao menos 100 GB livres, com mais de 16 GB de memória "altamente recomendados". **[Doc]** ([Chromium](https://chromium.googlesource.com/chromium/src/+/main/docs/windows_build_instructions.md))
- Seria refazer o trabalho do CEF. **[Opinião]**

**Electron**

- O código dele não cria contextos nem abas por CDP. **[Código]** ([fonte](https://raw.githubusercontent.com/electron/electron/main/shell/browser/ui/devtools_manager_delegate.cc)) Não resolve o problema.

**Motores leves**

- O Lightpanda não tem versão para Windows. **[Doc]** ([projeto](https://github.com/lightpanda-io/browser))
- O Obscura roda no Windows e passa em 67,6% dos testes de compatibilidade completos. **[Fornecedor]** ([teste](https://github.com/h4ckf0r0day/obscura-benchmark)) Serve para ler páginas, não para validar telas.

**WebDriver BiDi**

- No Chromium, ainda faltam recursos como transmissão de tela e acessibilidade. **[Doc]** ([Puppeteer](https://pptr.dev/webdriver-bidi)) Não achamos prova de que seja mais rápido.

**O caso mais parecido:** o cmux, também um terminal, está trocando o WebKit por um CEF próprio. **[Doc]** ([cmux](https://cmux.com/docs/nightly/next/browser.md)) Ele mantém uma versão modificada do CEF. **[Código]** ([PR 73774](https://github.com/manaflow-ai/cmux/pull/73774))

## 5. Arquitetura recomendada

```mermaid
flowchart LR
    A1[Agente 1] --> M[MCP do Kikito]
    A2[Agente 2] --> M
    S[Script Playwright] --> P[Proxy por agente]
    M --> G[Gerente de navegadores no Kikito]
    P --> G
    G -->|visível| W[WebView2: painel e logins do usuário]
    G -->|pipe| E[Edge sem janela: testes]
    E --> C1[Contextos do agente 1]
    E --> C2[Contextos do agente 2]
    C1 -.transmissão ou abrir cópia.-> W
```

**Regras do desenho**

1. **O dono é o Kikito, fora da thread da interface.** Há um processo MCP por agente; se cada um abrisse um navegador, não haveria teto comum.
2. **Usar pipe, não porta.** Não abre endereço na máquina. No código do Chromium, o navegador se fecha quando o pipe cai. **[Código]** ([fonte](https://raw.githubusercontent.com/chromium/chromium/main/chrome/browser/devtools/remote_debugging_server.cc))
3. **Pasta de dados própria**, separada do Edge do usuário. A Microsoft documenta esse uso. **[Doc]** ([Edge](https://learn.microsoft.com/en-us/microsoft-edge/devtools/protocol/))
4. **Copiar do Playwright a opção `--edge-skip-compat-layer-relaunch`.** Sem ela, o Edge pode se reabrir e perder o pipe. **[Código]** ([opções](https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/src/server/chromium/chromiumSwitches.ts)) Não copiar `--no-sandbox`.
5. **Só o Kikito fala direto com o navegador.** O Chromium aceita vários clientes, mas não separa um do outro. O proxy marca o dono de cada contexto, aba e sessão, e recusa o que não reconhece.
6. **`newContext()` funciona de verdade.** O proxy deixa o agente criar contextos e registra o dono.
7. **Teto global de páginas, com fila.** Em memória alta, a fila para antes de o Windows recusar memória.
8. **Tudo num Job Object.** O Windows encerra os processos se o Kikito cair e permite limitar CPU e prioridade. **[Doc]** ([limites](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information), [CPU](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information)) É o "modo jogo".
9. **Nunca encerrar pelo nome `msedge.exe`.** É também o navegador do usuário.

**Login**

- Padrão: conta de teste, com login feito no contexto do agente.
- A pedido do usuário: copiar os cookies só do site escolhido, pelo WebView2 aberto, e guardar apenas na memória.
- Limite: sessões presas ao aparelho guardam a chave fora do cookie. A cópia deve parar de valer quando o cookie curto expira; o exemplo oficial dura 10 minutos. **[Doc e opinião]** ([Chrome](https://developer.chrome.com/docs/web-platform/device-bound-session-credentials))
- Nesses casos, o agente usa a aba do WebView2.

**Ver na tela**

- `Page.startScreencast` envia imagens da página. Um quadro de 1280×720 pesa cerca de 54 KB. **[Doc]** ([agent-browser](https://agent-browser.dev/streaming))
- Ligar só na aba que o usuário está olhando.
- "Abrir cópia" recria o endereço no WebView2. Perde formulário pela metade e estado em memória.

**Quando o Edge não serve**

- A política `RemoteDebuggingAllowed` bloqueia porta e pipe. **[Doc]** ([Microsoft](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/remotedebuggingallowed)) `HeadlessModeEnabled` bloqueia o modo sem janela. **[Doc]** ([Microsoft](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/headlessmodeenabled))
- Ordem de reserva: Edge, Chrome instalado, *headless shell* baixado com aceite do usuário, WebView2.
- Não contornar política: avisar e usar a reserva permitida.

### Quando mudar de ideia

| Se a medição mostrar | Então |
|---|---|
| O Edge sem janela 30% mais lento ou mais pesado que o *headless shell* | Usar o *headless shell* como padrão de testes (b2) |
| O WebView2 atinge as metas em massa, sem o defeito #5588 e sem travar a interface | Ficar em (a) e parar na etapa 1 |
| O usuário precisa ver e mexer em muitas abas de teste ao vivo, e a transmissão não basta | Fazer protótipo de CEF |

## 6. Plano em etapas pequenas

| Etapa | O que fazer | Pronto quando |
|---|---|---|
| **0. Medir** | Rodar o roteiro da seção 8 no estado atual e no Edge sem janela | Há números de base e a tabela acima foi respondida |
| **1. Tirar as pausas** | Conexão que não fecha, eventos no lugar de `sleep`, pedidos em paralelo. Vale para os dois navegadores e depende da sessão do MCP paralelo | Abrir e fechar sem pausa fixa |
| **2. Abrir o Edge** | Achar o executável, pipe, pasta própria, Job Object, encerramento | 20 ciclos sem processo sobrando, com o Edge do usuário aberto |
| **3. Um agente, vários contextos** | `browser_open` com destino `teste`; as outras ferramentas iguais | Dois agentes no mesmo site não veem cookies um do outro |
| **4. Roteiro em massa** | `browser_batch` em várias abas ao mesmo tempo, com uma resposta curta: o que passou, o que falhou, onde parou | 50 endereços numa única chamada |
| **5. Proxy do Playwright** | Um endereço com senha por agente; `newContext()` e `newPage()` funcionando | Dois scripts juntos, sem ver nem fechar abas do outro |
| **6. Conforto** | Transmissão, "abrir cópia", cópia de login a pedido, modo jogo | O usuário acompanha sem perder o foco |
| **7. Aposentar o Opera** | Duas semanas de uso real com as metas cumpridas | Nenhuma tarefa voltou ao Opera |

**Ponto frágil da etapa 5.** O Playwright trata página de contexto desconhecido como do contexto padrão. O próprio código tem um lembrete para mudar isso. **[Código]** ([crBrowser.ts](https://raw.githubusercontent.com/microsoft/playwright/main/packages/playwright-core/src/server/chromium/crBrowser.ts)) Fixar versões testadas e repetir o teste a cada atualização.

Enquanto a etapa 5 não chega, vale o conselho atual do guia: testes que rodam sozinhos usam o navegador do próprio Playwright.

## 7. Metas

São propostas, não promessas. A etapa 0 pode corrigi-las. Referência: 8 núcleos, 16 threads, página local leve.

| Medida | Meta |
|---|---|
| Abrir aba em contexto já pronto, até `DOMContentLoaded` (p50 / p95) | 150 ms / 400 ms |
| Criar contexto (p50) | até 300 ms |
| Fechar aba (p50 / p95) | 50 ms / 150 ms |
| Ciclo abrir, conferir e fechar, 1 por vez | 120 por minuto |
| O mesmo, 8 ao mesmo tempo | **300 por minuto** |
| Páginas reais, 8 ao mesmo tempo | 60 por minuto |
| Custo do MCP por comando simples (p50) | até 10 ms |
| 50 endereços | 1 chamada ao modelo |
| Memória depois de 1.000 ciclos | até 15% acima da base |
| Interface do Kikito durante a carga | nenhuma pausa acima de 50 ms |
| Vazamento entre agentes | zero |
| Processos sobrando depois de fechar ou cair | zero |

A meta de 60 páginas reais está perto dos 56 por minuto que saem do teste da Bright Data (16 páginas em 17 s, com 1,5 s de espera fixa em cada).

## 8. Roteiro de medição

**Rodar só com a máquina livre, sem jogo e sem build.** Usar um perfil de laboratório (`WARP_DATA_PROFILE`), nunca o do usuário, e apagá-lo no fim. Saídas em `target/rascunho/medicao-navegador/`.

**Candidatos**

- A: Kikito atual, pelo MCP.
- B: WebView2 com a etapa 1 pronta.
- C: Edge instalado, sem janela.
- D: *headless shell*, só se já houver um na máquina ou o usuário aceitar o download.
- E: Playwright puro com o Edge, como régua.

**Páginas de teste, servidas localmente**

- `leve`: HTML simples.
- `app`: interface em JavaScript com lista e formulário.
- `lenta`: responde em 500 ms.
- Uma lista fixa de 16 sites públicos, só para o cenário de páginas reais.

**Cenários curtos.** Cada um dura até um minuto. Fazer 3 repetições, alternar a ordem dos candidatos e descartar o aquecimento.

| # | Cenário | O que anotar |
|---|---|---|
| 1 | Abrir o navegador a frio e a quente, 10 vezes | ms até o primeiro comando |
| 2 | Criar e destruir 50 contextos | p50, p95 |
| 3 | Abrir, conferir um texto e fechar, por 40 s, com 1, 4, 8 e 16 ao mesmo tempo | abas por minuto, p50, p95, erros |
| 4 | 500 comandos simples na mesma página | ms por comando, pelo MCP e direto |
| 5 | Manter 1, 10, 25 e 50 abas abertas | memória privada somada, número de processos |
| 6 | Captura de tela em aba de fundo, 50 vezes | ms, falhas, imagens vazias |
| 7 | O cenário 3 com a janela do Kikito em uso | maior pausa da interface |

**Provas de sim ou não**

1. **Defeito #5588:** abrir 10 controllers, fechar um por vez e conferir se os outros seguem conectados. Repetir 100 vezes.
2. **WebView2 e Playwright:** anotar a resposta exata de `Target.createTarget` e `Target.createBrowserContext`.
3. **Isolamento:** o agente 1 grava um cookie; o agente 2 tenta ler, listar, conectar e fechar.
4. **Queda:** encerrar o Kikito à força e conferir os processos daquela pasta de dados.
5. **Convivência:** abrir o Edge normal durante o teste e conferir que nada muda nele.

**Teste longo, separado:** 1.000 ciclos com 8 ao mesmo tempo. Medir a memória a cada 100. Ele define quando reciclar o navegador.

**Agente de verdade:** a mesma tarefa de 20 páginas, com uma chamada por passo e com um roteiro só. Anotar tempo total, tempo de modelo, tempo de navegador, chamadas, tokens e acertos. É a medição que não achamos publicada.

**Modo jogo:** comparar quadros por segundo com e sem carga, só quando o usuário quiser.

## 9. O que ficou sem confirmação

- Abas por minuto em qualquer uma das opções.
- Tempo de criação do WebView2 com o navegador quente.
- Se o defeito #5588 ocorre no Kikito.
- O que o WebView2 responde a `createTarget` e `createBrowserContext`.
- Memória por contexto no Edge para Windows.
- Diferença real entre *headless shell* e modo novo.
- Pipe contra WebSocket em velocidade.
- Peso da transmissão de tela na CPU e efeito dos testes num jogo.
- Sessões presas ao aparelho dentro do WebView2.

## Método

Cinco frentes de pesquisa cobriram Playwright, WebView2, agentes, alternativas e o modelo híbrido.

Conferimos de novo, direto na fonte:

- os trechos citados do Playwright e do Chromium;
- as issues #5588, #5557, #4357 e #4379;
- os números de Bright Data, BotBrowser, Agent JIT e Skim;
- o ganho em tempo e chamadas do formulário de 28 campos;
- a política `RemoteDebuggingAllowed` e o aviso sobre opções do WebView2;
- o tamanho do *headless shell*.

Os demais números vieram de uma leitura única, com extrator automático. Convém reabrir o link antes de citá-los fora daqui.
