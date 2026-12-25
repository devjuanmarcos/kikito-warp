# remorses/playwriter

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 4215 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript: extensão do Chrome e retransmissor em Node |
| Windows | parcial: o README só cita WSL na tabela de acesso remoto; uso nativo (não confirmado) |

## O que é
Extensão e retransmissor que deixam o Playwright controlar o Chrome da pessoa, com várias sessões ao mesmo tempo. É a referência para o nosso endereço de DevTools por agente.

## Como funciona
O retransmissor (`playwriter/src/cdp-relay.ts`) escuta em `127.0.0.1:19988` e se passa por um navegador. A extensão (`extension/src/background.ts`) executa os comandos com `chrome.debugger`. Quem é dono de cada aba fica em `playwriter/src/relay-state.ts`. O código do agente roda em `playwriter/src/executor.ts`.

## Respostas às perguntas

**1. Abas.** `Target.createTarget` abre com `active:false` e já marca o dono. Popup herda o dono de quem o abriu, por `webNavigation.onCreatedNavigationTarget`; o código evita `openerTabId`, que não é confiável. Iframe e worker herdam da página.

**2. Conexão e dono.** O cliente usa `/cdp/<cliente>?session=<sessão>`: o endereço diz quem ele é. O dono da aba é `relayInstanceId:sessionId`; a instância evita confundir com aba de um retransmissor antigo.

**Filtro de `Target.*`** (`canClientSeeTarget` e `routeCdpCommand`, em `playwriter/src/cdp-relay.ts`):

| Método | O que o retransmissor faz |
|---|---|
| `Target.setAutoAttach` na raiz | responde `{}` e emite `Target.attachedToTarget` só das abas visíveis; não cria aba |
| `Target.setAutoAttach` numa sessão | reemite os workers daquela página antes de responder |
| `Target.setDiscoverTargets` | responde `{}` e emite `Target.targetCreated` das visíveis |
| `Target.getTargets` | lista só as visíveis |
| `Target.getTargetInfo` | recusa a alheia; sem id, devolve a primeira visível |
| `Target.attachToTarget` | recusa a alheia; na própria, devolve a sessão que já existe |
| `Target.createTarget` | cria em segundo plano, com o dono do cliente |
| `Target.closeTarget` | passa antes pela checagem de dono |
| `Target.attachToBrowserTarget` | devolve sessão virtual, que só aceita comandos `Playwriter.*` |
| Qualquer comando com `sessionId` | acha a aba da sessão e checa o dono |
| `Storage.clearCookies` | recusado: apagaria os cookies do perfil inteiro |

Os eventos passam pelo mesmo filtro: acha a aba pela sessão ou pelo `targetId` e entrega só a quem pode vê-la. Resposta de comando volta só ao cliente que pediu.

**3. Fila.** Uma execução por vez em cada sessão; sessões diferentes correm em paralelo. O padrão é 10 s por execução.

**5. Diferença e ref.** `playwriter/src/diff-utils.ts` compara texto, com 3 linhas de contexto; se metade das linhas mudou, manda tudo. As refs são renumeradas a cada leitura (`playwriter/src/aria-snapshot.ts`): não são estáveis.

## O que aproveitar no Kikito

### Endereço de DevTools por agente
- **O que a pessoa ganha:** `connectOverCDP` funciona sem ver nem fechar a aba de outro agente.
- **Como fizeram:** a sessão vem no endereço e toda mensagem passa pela checagem de dono. `playwriter/src/cdp-relay.ts`
- **Detalhe que importa:** filtrar a lista não basta. É preciso filtrar comando, evento, download, popup, iframe e também `/json/list`.

### Anexação fabricada pelo retransmissor
- **O que a pessoa ganha:** o Playwright conecta rápido e começa só com as abas dele.
- **Como fizeram:** respondem `{}` ao `setAutoAttach` e emitem os eventos das abas permitidas, com `waitingForDebugger:false`. `playwriter/src/cdp-relay.ts`
- **Detalhe que importa:** alvo barrado que espera o depurador precisa de `Runtime.runIfWaitingForDebugger`, senão trava.

### Popup com o dono de quem abriu
- **O que a pessoa ganha:** a janela de login aparece para o agente certo.
- **Como fizeram:** guardam a relação entre as abas por 10 s e copiam o dono. `extension/src/background.ts`
- **Detalhe que importa:** hoje `claim`, em `crates/kikito_browser/src/browser/pages.rs`, trata popup sem aba como sem dono.

### Foco simulado só durante o uso
- **O que a pessoa ganha:** a aba de fundo responde como ativa sem ficar assim para sempre.
- **Como fizeram:** contam quantas execuções usam a aba e desligam na última; o pedido do Playwright é ignorado. `playwriter/src/cdp-relay.ts`
- **Detalhe que importa:** sem contagem, um agente desliga o foco simulado do outro.

### Porta fechada para páginas
- **O que a pessoa ganha:** um site aberto não consegue controlar o navegador.
- **Como fizeram:** recusam `Origin` de página e `Host` que não seja local. `playwriter/src/cdp-relay.ts`
- **Detalhe que importa:** a checagem de `Host` barra troca de DNS, que passa pela checagem de origem.

## Ressalvas
- O filtro falha aberto: cliente sem sessão vê tudo, aba cujo dono sumiu fica visível e evento sem aba vai a todos. No Kikito deve falhar fechado.
- `/json/list` não filtra por dono.
- Cookies são do perfil inteiro. Dono de aba não separa logins.
- A aba tem uma só sessão de depuração, dividida entre clientes: tamanho e tema são comuns. O Kikito fala CDP direto e pode abrir uma sessão por cliente (não testado).
- Usa uma versão própria do Playwright (`@xmorse/playwright-core`). A sequência acima precisa de teste com o Playwright comum.
