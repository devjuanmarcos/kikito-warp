# shuttle-browser/shuttle

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 92 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | BSD-3-Clause · pode adaptar código, citando a origem |
| Stack | Chromium modificado, C++; `agent-browser` empacotado para ler e agir nas páginas |
| Windows | não nativo: o README manda usar a versão Linux no WSL2, e a versão v160.1.0 só tem pacotes para macOS e Linux |

## O que é
Um Chromium feito para vários agentes ao mesmo tempo, com servidor MCP dentro do navegador. Cada agente tem identidade e login próprios, e as abas dele formam um grupo com nome e cor.

## Como funciona
1. Um **agente** é uma identidade guardada; uma **sessão** é uma execução dele (`chrome/browser/shuttle/session_manager.h`).
2. Cada agente usa uma partição de armazenamento própria no mesmo perfil (`chrome/browser/shuttle/agent_partition.cc`).
3. A aba nasce oculta, já reservada à sessão antes de entrar na barra, e só depois carrega o endereço (`chrome/browser/shuttle/session_manager.cc`).
4. O CDP de cada sessão passa por um filtro que só deixa ver as próprias abas (`chrome/browser/shuttle/session_cdp_filter.cc`).
5. As ações de página vão para o `agent-browser` empacotado (`chrome/browser/shuttle/page_tools.cc`).

## O que aproveitar no Kikito

### Filtro de CDP por dono
- **O que a pessoa ganha:** mesmo com CDP bruto, um agente não vê, fecha nem comanda a aba de outro.
- **Como fizeram:** `Target.getTargets` volta filtrado; `attachToTarget`, `closeTarget`, `activateTarget` e outros exigem que o alvo seja da sessão. `chrome/browser/shuttle/session_cdp_filter.cc`
- **Detalhe que importa:** também bloqueiam `Target.exposeDevToolsProtocol`, `Target.attachToBrowserTarget`, `Browser.crash` e gravação da janela inteira. Mensagem que o filtro não consegue ler é recusada, não repassada. No Kikito, `browser_cdp` já recusa `Target.*` e `Browser.*` (`is_blocked_command`); quem usa a porta de depuração direto, como o Playwright, ainda vê tudo.

### Trazer para a frente sem roubar a tela
- **O que a pessoa ganha:** o agente troca de aba e nada pula na frente do trabalho dela.
- **Como fizeram:** `Page.bringToFront` é interceptado. A aba só é selecionada se a janela não estiver em uso e se a aba à mostra não for de outra sessão. `chrome/browser/shuttle/session_manager.cc`
- **Detalhe que importa:** nunca ativa a janela nem o aplicativo. No CDP bruto do Kikito, esse método merece o mesmo desvio.

### Sessão que vence por inatividade
- **O que a pessoa ganha:** abas esquecidas por agentes somem sozinhas.
- **Como fizeram:** 30 minutos por padrão, conferidos a cada 5 s. `chrome/browser/shuttle/session_manager.cc`
- **Detalhe que importa:** chamada em andamento conta como atividade, e aba que a pessoa está olhando não fecha. O relógio usado não anda com a máquina suspensa. O Kikito tem reserva de 5 minutos por aba; falta não vencer no meio de uma chamada longa (não confirmado).

### Agente descartável
- **O que a pessoa ganha:** teste limpo, sem sobras de login em disco.
- **Como fizeram:** agente `tmp-` com armazenamento só em memória, apagado após 15 minutos parado e limitado a 50 de uma vez. `chrome/browser/shuttle/mcp_tools.cc`
- **Detalhe que importa:** no WebView2 o caminho equivalente é perfil com modo privado nas opções do controlador.

### Limite global de capturas
- **O que a pessoa ganha:** dez agentes fotografando telas não esgotam a memória.
- **Como fizeram:** 4 capturas ao mesmo tempo somando todas as sessões, e teto de 64 megapixels. `chrome/browser/shuttle/page_tools.cc`
- **Detalhe que importa:** como o Kikito tem um processo MCP por terminal, o limite teria de ficar no aplicativo, não no MCP.

### Devolver ou entregar a aba
- **O que a pessoa ganha:** arrastar uma aba para o grupo do agente a entrega; tirar do grupo a devolve.
- **Como fizeram:** funções `HandTabToAgent` e `TakeBackTab`. `chrome/browser/shuttle/session_manager.cc`
- **Detalhe que importa:** uma página não troca de armazenamento. A aba é reaberta no outro lado, e o que estava digitado se perde.

## Ressalvas
- A aba oculta fica acordada por `IncrementCapturerCount`, função interna do Chromium. O WebView2 não a oferece; ali valem o controlador visível fora da cena e o foco emulado.
- Partição por agente também é interna. No WebView2 usa-se perfil.
- O bloqueio de `Target.createBrowserContext` quebra ferramentas que criam contexto próprio; eles pedem um agente novo pelo MCP.
- Manter um Chromium próprio exige acompanhar cada versão de segurança. Não serve de caminho para o Kikito.
- A árvore coletada está cortada; li só a pasta `chrome/browser/shuttle`.
- Os 92 favoritos e a criação em 2026-10-05 indicam projeto muito novo.
