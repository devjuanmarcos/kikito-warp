# browser-use/browser-use

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 124327 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | MIT · pode adaptar código |
| Stack | Python, CDP direto |
| Windows | sim: o README trata do Chrome no Windows |

A versão 1.0 trocou a lista de ações por Python com CDP. A posse das abas vive na dependência `browser-use/browser-harness` (19581 estrelas, MIT, v0.1.16), citada aqui pelo nome do arquivo.

## O que é
Agente de navegador e linha de comando em que o modelo escreve Python curto com funções prontas e CDP cru.

## Como funciona
`browser_use/cli.py` e `browser_use/mcp/cli_mcp.py` mandam o código para o harness. No agente, o código roda num processo persistente (`browser_use/repl/session.py` e `browser_use/repl/worker.py`). Um processo de fundo do harness (`daemon.py`) guarda **uma** conexão com o navegador, dividida entre todos os agentes.

## Respostas às perguntas

**Abas por agente.** É o desenho mais completo dos sete, em `daemon.py` do harness:
- cada aba tem no máximo um dono; o dono vem de `BH_OWNER`, depois de `CLAUDE_CODE_SESSION_ID` ou `CODEX_THREAD_ID`; subagentes herdam o do pai e dividem as abas;
- agente novo ganha aba própria em segundo plano, nunca a da pessoa;
- `list_tabs()` mostra `you`, `None` (da pessoa, livre) ou `taken`, sem título nem endereço;
- anexar, fechar ou ativar aba alheia devolve `tab-taken` e nada é enviado;
- pop-up pertence ao dono de quem o abriu;
- `release_tabs()` fecha as abas que o agente abriu e não marcou, e devolve as demais;
- após 30 min parado, as abas secundárias ficam livres; após 24 h, a última também.

**Funções:**

| Grupo | Nomes |
|---|---|
| Abas | new_tab(url), list_tabs, current_tab, switch_tab, activate_tab, close_tab, mark_tab(tab, marca), release_tabs, name_session |
| Página | goto_url, page_info, js(expressão, target_id), wait_for_load, wait_for_element, wait_for_network_idle, capture_screenshot(full, max_dim), iframe_target |
| Entrada | click_at_xy, type_text, fill_input, press_key, dispatch_key, scroll, upload_file |
| Livre | cdp("Domínio.método"), drain_events, http_get |
| MCP | browser_exec(code), browser_screenshot(full, max_dim), browser_login e uma de retorno ao fabricante |

**Emulação.** Sem função pronta: usa `cdp("Emulation...")`. Persiste porque a sessão CDP da aba fica aberta no processo de fundo.

**Leitura.** Árvore de acessibilidade filtrada em Python. O modo rápido (`browser_use/ax.py`) imprime `[id] papel "nome"`, com o id do nó no Chrome e `*` no que é novo desde a última leitura.

**Esperas.** `browser_use/repl/network_idle.py` ignora workers e iframes de outro processo, que nunca terminam na sessão da aba. Diálogo aberto vira erro que ensina a resolver (`browser_use/repl/capture.py`).

**Conexão CDP.** Endereço HTTP ou WebSocket do navegador. Uma só conexão, porque o Chrome pede permissão a cada nova.

**Instruções ao agente.** `browser_use/skills/browser-use/SKILL.md` e `browser_use/agent/prompt.py`.

## O que aproveitar no Kikito

### Dono de aba no processo central
- **O que a pessoa ganha:** agentes de projetos diferentes param de disputar e fechar abas.
- **Como fizeram:** três mapas em memória (aba, sessão CDP e dono), gravados em disco. Toda chamada passa por eles, inclusive CDP cru: `Target.attachToTarget`, `closeTarget` e `activateTarget` são barrados. `daemon.py` do harness; o dono é resolvido em `browser_use/browser/browser.py`
- **Detalhe que importa:** precisa ficar onde está a única conexão. No Kikito, no aplicativo, e não em cada processo MCP.

### Erro único quando a aba sumiu
- **O que a pessoa ganha:** o agente descobre a perda antes de agir na aba errada.
- **Como fizeram:** o próximo comando devolve uma vez `tab-closed`, `tab-released` ou `tab-crashed`, diz que nada foi enviado e lista as abas que restam.
- **Detalhe que importa:** sessão CDP vencida é reanexada à **mesma** aba uma vez, nunca a outra.

### Entregar ou limpar no fim
- **O que a pessoa ganha:** as abas esquecidas somem, e as que ela precisa ver ficam.
- **Como fizeram:** `mark_tab` com `deliverable` ou `handoff`; `release_tabs` fecha só o que o agente abriu e não marcou.
- **Detalhe que importa:** aba que era da pessoa nunca é fechada, só devolvida. A última página real também fica.

### Eventos só para o dono
- **O que a pessoa ganha:** o console, a rede e os downloads de um agente não aparecem no outro.
- **Como fizeram:** cada evento CDP é entregue pelo `sessionId`; downloads, pelo quadro de origem. Só a aba atual transmite rede.
- **Detalhe que importa:** sem o último cuidado, uma aba de fundo barulhenta expulsa os eventos úteis da fila de 500.

### Captura de aba oculta
- **O que a pessoa ganha:** imagem sem trocar a aba que ela está vendo.
- **Como fizeram:** tentam primeiro em segundo plano, por 10 s, e só ativam se vencer o prazo. `browser_use/repl/capture.py`
- **Detalhe que importa:** com diálogo aberto a página não responde; a sondagem de visibilidade é pulada.

### Resposta curta depois de cada ação
- **O que a pessoa ganha:** o agente sabe se o clique fez algo.
- **Como fizeram:** uma sonda conta mudanças reais do DOM e devolve `navigated`, `page changed` ou `no change`. `browser_use/ax.py`
- **Detalhe que importa:** atributo regravado com o mesmo valor e animação de estilo não contam como mudança.

## Ressalvas
- A trava é por acordo: quem usa outro `BH_OWNER`, ou fala direto com a porta CDP, passa por ela.
- Python livre dá poder demais para ser a ferramenta padrão do Kikito; aproveitar a posse, não o formato.
- A marca do dono é gravada no título da página, por JavaScript. No Kikito ela pode ficar na própria aba, sem tocar no site.
- A skill pede que o agente envie um retorno ao fabricante a cada uso. Não copiar.
