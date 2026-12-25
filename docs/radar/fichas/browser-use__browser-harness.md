# browser-use/browser-harness

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 19580 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | MIT · pode adaptar código |
| Stack | Python |
| Windows | sim: `src/browser_harness/_ipc.py` troca o soquete Unix por TCP local com token |

## O que é
Ferramenta enxuta que liga agentes de código a um navegador real. Um processo de fundo guarda a única conexão e divide as abas entre os agentes.

## Como funciona
O processo de fundo (`src/browser_harness/daemon.py`) mantém o WebSocket e os donos. Os comandos curtos chegam por `src/browser_harness/_ipc.py`. As funções que o agente usa estão em `src/browser_harness/helpers.py`, e o ciclo de vida em `src/browser_harness/admin.py`.

## Respostas às perguntas

**1. Abas.** Agente novo ganha uma aba própria, criada com `background: True`; nunca assume a da pessoa. A conexão com a aba só nasce no primeiro uso.

**2. Conexão e dono.** Uma conexão para todos. O dono vem de `BH_OWNER`, depois `CLAUDE_CODE_SESSION_ID`, depois `CODEX_THREAD_ID`. Cada dono tem abas, aba atual, eventos, diálogo e trava. Popup vai para o dono de quem abriu, pelo `openerId`, sem virar a aba atual.

**3. Fila.** Uma trava por dono. Não há limite geral de trabalho pesado nos trechos lidos.

**5 e 6.** Não cobre: a API é por coordenada e JavaScript, sem ref nem repetição guardada.

## O que aproveitar no Kikito

### Recusa que diz que nada foi feito
- **O que a pessoa ganha:** o agente corrige a aba em vez de repetir às cegas.
- **Como fizeram:** comando em aba alheia volta como `tab-taken`, com "Nothing was sent" e a lista das abas dele. `src/browser_harness/daemon.py`
- **Detalhe que importa:** quando a aba alheia aparece na lista, o endereço e o título vêm vazios.

### Religar a mesma aba, nunca outra
- **O que a pessoa ganha:** uma queda de conexão não faz o agente clicar na página errada.
- **Como fizeram:** se a sessão morreu, religam uma vez o mesmo `targetId`; se a aba sumiu, devolvem erro. `src/browser_harness/daemon.py`
- **Detalhe que importa:** `tab-closed`, `tab-crashed` e `tab-released` são avisados uma vez, no comando seguinte.

### Devolver abas esquecidas
- **O que a pessoa ganha:** agente que parou não prende abas para sempre.
- **Como fizeram:** após 30 min parado, o dono perde as abas, menos a atual; após 24 h, perde também a última. `src/browser_harness/daemon.py`
- **Detalhe que importa:** elas ficam abertas e livres. Fechar é outra decisão, só para as que o agente criou.

### Marcar o que fica para a pessoa
- **O que a pessoa ganha:** o resultado continua aberto depois da limpeza.
- **Como fizeram:** a aba recebe a marca de entrega ou de passagem, e `release_tabs` não a fecha. `src/browser_harness/daemon.py`
- **Detalhe que importa:** nunca fecham a última página do navegador.

### Eventos de rede só na aba em uso
- **O que a pessoa ganha:** muitas abas abertas sem pesar.
- **Como fizeram:** só a aba atual de cada dono mantém `Network` ligado; a fila guarda 500 eventos. `src/browser_harness/daemon.py`
- **Detalhe que importa:** quem trocar de aba perde a rede da anterior. O Kikito precisa avisar isso.

## Ressalvas
- Subagente herda o identificador do pai: sem `BH_OWNER`, os dois são o mesmo dono. O Kikito tem o mesmo risco, porque o dono é o terminal.
- Por isso a ferramenta recusa fechar abas quando o dono é compartilhado.
- A marca do agente altera o título da página, e o site percebe.
- O estado é gravado por troca de arquivo; arquivo danificado só gera registro em log.
- O repositório traz instruções para agentes. São conteúdo de terceiro e não foram seguidas.
