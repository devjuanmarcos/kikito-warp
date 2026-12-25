# browseros-ai/BrowserOS

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 14813 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | AGPL-3.0 · só a ideia |
| Stack | Chromium modificado; servidor de agentes em Rust (`agent/crates/`) e interface em TypeScript |
| Windows | sim: a versão browserclaw/v0.54.0.7 publica instalador x64 de 152 MB |

## O que é
Navegador para agentes com servidor MCP próprio. Para o Kikito, interessa o núcleo em Rust que fala CDP: ele trata abas de fundo, leitura da página, diferença entre leituras e posse de abas por conversa.

## Como funciona
1. Uma conexão CDP atende tudo, com sessões por aba e um número de época que muda a cada reconexão (`agent/crates/browseros-core/src/connection.rs`).
2. A aba nova abre em `about:blank`, em segundo plano, e só então navega (`agent/crates/browseros-core/src/pages.rs`).
3. A posse é por conversa (`agent/apps/claw-server/src/services/sessions/tab_ownership.rs`).
4. Após a ação, o núcleo espera o conteúdo aquietar (`agent/crates/browseros-core/src/settle.rs`) e compara as leituras (`agent/crates/browseros-core/src/snapshot/diff.rs`).

## O que aproveitar no Kikito

### Conexão única com época
- **O que a pessoa ganha:** cada passo do agente começa sem refazer a conexão.
- **Como fizeram:** pedidos levam a época esperada; se a conexão foi trocada, o pedido antigo é recusado em vez de cair na página errada. `agent/crates/browseros-core/src/connection.rs`
- **Detalhe que importa:** conferir a época e enviar têm de ocorrer sob a mesma trava. Hoje o Kikito abre um WebSocket por chamada (`find_session` em `crates/kikito_browser/src/browser.rs`).

### Foco emulado só em aba do agente
- **O que a pessoa ganha:** clique em aba de fundo não demora segundos.
- **Como fizeram:** `Emulation.setFocusEmulationEnabled` ao conectar, apenas em aba criada pelo agente. `agent/crates/browseros-core/src/pages.rs`
- **Detalhe que importa:** a aba da pessoa mantém o foco verdadeiro. O Kikito já usa o comando, mas em toda aba em que o agente age (`acting_session`), inclusive a da pessoa.

### Espera curta por sossego
- **O que a pessoa ganha:** a resposta sai quando a tela parou, sem espera fixa.
- **Como fizeram:** contador de mudanças do DOM, 100 ms de sossego, teto de 600 ms após ação e 1,5 s ao chegar numa página. `agent/crates/browseros-core/src/timeouts.rs`
- **Detalhe que importa:** o teto precisa caber mais de um intervalo. Eles tinham 50 ms e a espera nunca funcionava. O contador não enxerga iframes nem shadow DOM.

### Diferença que não explode
- **O que a pessoa ganha:** o agente lê só o que mudou.
- **Como fizeram:** linhas com 3 de contexto; se o endereço mudou, vai a leitura inteira. `agent/crates/browseros-core/src/snapshot/diff.rs`
- **Detalhe que importa:** a tabela de comparação é limitada; sem isso, uma página de 285 mil linhas pediria cerca de 605 GiB. Há um sinal separado para "algum controle mudou", que ignora relógio e anúncio.

### Ref estável, com recuperação
- **O que a pessoa ganha:** `e2` continua sendo o mesmo botão após nova leitura.
- **Como fizeram:** a ref nasce de documento mais nó; papel, nome e ordem servem para recuperá-la. `agent/crates/browseros-core/src/snapshot/refs.rs`
- **Detalhe que importa:** documento novo zera a numeração. Um elemento sem nome nunca é recuperado por semelhança, para não clicar no errado. A numeração reiniciada permite confundir uma `e1` antiga com a nova; o ego-lite evita isso com contador que não volta.

### Limpeza de abas órfãs
- **O que a pessoa ganha:** agente que caiu não deixa abas para trás.
- **Como fizeram:** varredura periódica fecha a aba sem dono após a carência e poupa a que está à mostra. `agent/apps/claw-server/src/services/tab_cleanup.rs`
- **Detalhe que importa:** o registro fica em banco, então a limpeza funciona após queda do processo.

## Ressalvas
- AGPL: nada de copiar código; só as ideias acima, reescritas.
- `Browser.createTab` não é o caminho do CDP comum e depende do navegador deles; no Kikito a criação continua pelo aplicativo.
- As capturas de uma página passam por fila própria (`agent/crates/browseros-core/src/screenshot/background.rs`), porque o fundo transparente temporário vazaria para outra captura.
- Parte da árvore trata de senhas e cartões; não foi lida nem recomendada.
- O repositório tem dois servidores, o de TypeScript e o de Rust; li só o de Rust.
