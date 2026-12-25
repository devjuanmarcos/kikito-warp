# browserbase/stagehand

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 26419 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript, motor CDP próprio, linha de comando `browse` |
| Windows | sim: o README da linha de comando cita teste no Windows |

## O que é
Biblioteca de automação com IA e a linha de comando `browse`, que dá ao agente um navegador local, conectado por CDP ou na nuvem da Browserbase.

## Como funciona
Cada `--session` tem um processo de fundo (`packages/cli/src/lib/driver/daemon/server.ts`) com um gerente de sessão (`packages/cli/src/lib/driver/session-manager.ts`). O motor fala CDP sem Playwright (`packages/extension/understudy/context.ts` e `packages/extension/understudy/page.ts`).

## Respostas às perguntas

**Abas por agente.** Uma sessão por agente, e cada uma abre o próprio navegador. Ao conectar por `--cdp`, a sessão enxerga as abas que o navegador tiver; não encontrei dono nem trava. `tab close` recusa apenas a última aba (`packages/cli/src/lib/driver/commands/tabs.ts`). A limpeza é pedida pelo agente, com `browse stop`.

**Comandos de navegador:**

| Grupo | Nomes |
|---|---|
| Navegar | open(url), reload, back, forward, wait(load, selector, timeout) |
| Ler | snapshot(--full e filtros), get(url, title, text, html, value, markdown), is, eval, screenshot(--path) |
| Agir | click(ref), fill(ref, texto), type, press, select, upload, highlight, mouse(click, hover, drag, scroll), cursor |
| Abas e rede | tab(list, new, switch, close), network(on, off, path, clear), cdp |
| Sessão | status, stop(--force), doctor(--json), viewport(largura, altura, --scale) |
| Skills | skills(add, find, install, list, show) |

Há ainda `cloud`, `functions` e `templates`, da Browserbase.

**Emulação.** Pela linha de comando, só largura, altura e escala (`packages/cli/src/commands/viewport.ts`), com `Emulation.setDeviceMetricsOverride`. Não encontrei comando de toque, tema, rede, CPU, fuso, idioma ou localização. Persiste enquanto o processo de fundo vive.

**Leitura.** `packages/extension/understudy/a11y/snapshot/capture.ts` junta árvore de acessibilidade e DOM, atravessa iframes e shadow DOM e gera refs `@0-5` (quadro e nó). A parte do nó é o id dele no Chrome, mas a skill manda reler antes de reusar uma ref. Filtros por profundidade, texto e modo compacto; não há diferença entre leituras.

**Esperas.** `packages/extension/understudy/lifecycleWatcher.ts` cobre carga, DOM e rede parada. Não encontrei comando para diálogos ou downloads na linha de comando.

**Conexão CDP.** Porta, WebSocket ou `--auto-connect`, que procura navegadores locais (`packages/cli/src/lib/driver/local-cdp-discovery.ts`). Aba nova usa `Target.createTarget`, seguido de `Target.activateTarget`.

**Instruções ao agente.** `packages/cli/skills/browse/SKILL.md`: usar `--session` em todo trabalho, reler depois de cada ação e `doctor` antes de investigar.

## O que aproveitar no Kikito

### Só ativar quando a aba muda
- **O que a pessoa ganha:** o foco não pula para o navegador a cada comando do agente.
- **Como fizeram:** comparam com a aba já ativa e pulam a ativação repetida. `packages/cli/src/lib/driver/session-manager.ts`
- **Detalhe que importa:** o comentário registra que `Target.activateTarget` levanta o aplicativo inteiro. No Kikito, o melhor é não ativar nunca.

### Erros com código estável
- **O que a pessoa ganha:** o agente reage ao tipo do erro, e não a um texto solto.
- **Como fizeram:** traduzem as mensagens do motor em `element_not_found`, `wait_timeout`, `navigation_timeout`, `page_unresponsive`, `browser_disconnected`, `cdp_unreachable` e `last_tab`. `packages/cli/src/lib/driver/error-classifier.ts`
- **Detalhe que importa:** a mensagem já traz o próximo comando, como reler a página para obter refs novas.

### Filtro na leitura mantendo os pais
- **O que a pessoa ganha:** achar um botão numa página enorme com poucas linhas.
- **Como fizeram:** filtram por texto ou expressão regular e mantêm os ancestrais de cada linha. `packages/cli/src/lib/driver/commands/snapshot-format.ts`
- **Detalhe que importa:** é só tratamento de texto sobre a árvore pronta; cabe no `browser_read` sem mudar o leitor.

### Parar de insistir numa conexão morta
- **O que a pessoa ganha:** erro rápido no lugar de uma espera a cada chamada.
- **Como fizeram:** depois da falha, repetem o mesmo erro até vencer um intervalo crescente; na terceira falha, acrescentam uma dica. `packages/cli/src/lib/driver/session-manager.ts`
- **Detalhe que importa:** o intervalo zera quando a configuração muda ou a conexão funciona.

### Diagnóstico em um comando
- **O que a pessoa ganha:** saber na hora se o problema é porta, processo ou página.
- **Como fizeram:** `browse doctor`, com saída em JSON para outro agente ler. `packages/cli/skills/browse/SKILL.md`
- **Detalhe que importa:** parar uma sessão que não existe conta como sucesso, o que simplifica a limpeza.

## Ressalvas
- Abrir aba ativa a página nova: não serve como modelo de segundo plano.
- Parte grande do projeto aponta para a nuvem paga da Browserbase.
- A versão 4 mudou o motor; exemplos antigos com Playwright não valem.
