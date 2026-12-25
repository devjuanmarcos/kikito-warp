# web-infra-dev/midscene

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 16081 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript; agente comum sobre Puppeteer, Playwright, extensão do Chrome e celular |
| Windows | parcial: há PowerShell no repositório, mas não conferi o navegador no Windows (não confirmado) |

## O que é
Projeto chinês que testa telas por instruções em linguagem natural. O diferencial para nós é o cache: na segunda vez, a tarefa é repetida sem o modelo planejar nem localizar, e o registro ruim é trocado no lugar.

## Como funciona
O cache é um arquivo YAML por identificador escolhido por quem usa (`packages/core/src/agent/task-cache.ts`). São dois tipos de registro:

| Tipo | Guarda | Chave |
|---|---|---|
| `plan` | o fluxo inteiro, como YAML executável (`yamlWorkflow`) | texto do pedido e contexto |
| `locate` | os XPaths do elemento | texto da descrição e contexto |

A comparação é igualdade exata do pedido (`isDeepStrictEqual`). Nem endereço nem tamanho da tela entram na chave (`packages/core/src/agent/prompt-context.ts`).

**Repetir.** `packages/core/src/agent/agent.ts` procura o plano. Se achar e o fluxo não estiver vazio, executa o YAML. Cada elemento é buscado nesta ordem: ponto dado pelo plano, XPath, cache de localização e só então o modelo (`packages/core/src/agent/task-builder.ts`).

**Validar.** O XPath só serve se casar com exatamente um elemento. Zero ou vários contam como falha (`packages/shared/src/extractor/locator.ts`).

**Consertar.** São dois caminhos:
- localização falhou: o modelo localiza de novo e o registro é atualizado;
- o plano inteiro falhou: replaneja na hora e grava um fluxo vazio. O vazio conta como falta na próxima vez, e só então o plano novo é gravado.

**Modos.** `read-write`, `read-only` e `write-only` (`packages/core/src/agent/cache-config.ts`). O identificador é obrigatório: `cache: true` sozinho dá erro.

**Ponte.** A extensão fala com um servidor local e aceita um cliente por vez, com chamada limitada a 30 s (`packages/web-integration/src/bridge-mode/common.ts`, `packages/web-integration/src/bridge-mode/io-server.ts`). A aba nova é ativada por padrão; `activateTab: false` evita isso.

## O que aproveitar no Kikito

### Dois caches: fluxo e elemento
- **O que a pessoa ganha:** repetir um login ou cadastro sem gastar uma chamada do modelo por clique.
- **Como fizeram:** o plano repete a sequência; a localização salva só o alvo. Mudar um botão invalida um passo, não o fluxo. `packages/core/src/agent/task-cache.ts`
- **Detalhe que importa:** a chave deles não tem endereço. No Kikito, incluir origem, caminho sem parâmetros e largura: a mesma frase em duas telas aponta para botões diferentes.

### Um resultado ou nada
- **O que a pessoa ganha:** o passo antigo não clica no botão errado em silêncio.
- **Como fizeram:** XPath por texto na folha e por posição nos ancestrais; casou com mais de um, descarta. `packages/shared/src/extractor/locator.ts`
- **Detalhe que importa:** unicidade não prova identidade. Um XPath por posição ainda casa com um só elemento depois que a lista mudou de ordem. Conferir também papel e nome acessível.

### Descrição sensível à ordem
- **O que a pessoa ganha:** "o primeiro da lista" continua sendo o primeiro, mesmo com outro texto.
- **Como fizeram:** um modelo decide, ao gravar, se a descrição depende da ordem; se sim, o XPath usa posição, não texto. `packages/web-integration/src/common/cache-helper.ts`
- **Detalhe que importa:** no Kikito o próprio agente que chama pode informar isso num campo, sem chamada extra. Se a consulta falhar, eles assumem que não depende.

### Registro envenenado é trocado no lugar
- **O que a pessoa ganha:** o conserto vale de verdade; o erro não volta a cada execução.
- **Como fizeram:** se a ação falhou com o elemento vindo do cache, o registro é marcado como vencido e o próximo achado o substitui. `packages/core/src/agent/task-cache.ts`; teste em `packages/core/tests/unit-test/task-cache-poisoning.test.ts`
- **Detalhe que importa:** acrescentar em vez de trocar deixava o registro ruim na frente para sempre. Pedidos repetidos na mesma execução precisam de um registro por ocorrência, usados em ordem.

### Arquivo ilegível é erro
- **O que a pessoa ganha:** o fluxo gravado não some por causa de uma vírgula.
- **Como fizeram:** estrutura inválida interrompe com o campo culpado, pois começar vazio apagaria o original na próxima gravação. `packages/core/src/agent/task-cache.ts`
- **Detalhe que importa:** a escrita deles é direta (`writeFileSync`), sem trava nem troca atômica. Com um processo MCP por terminal, o Kikito precisa das duas.

### Janela aberta pela página herda o dono
- **O que a pessoa ganha:** a janela de login fica com o agente que a abriu; a de outro agente é ignorada.
- **Como fizeram:** só acompanha um alvo novo se o `opener` já for dele, e fecha os filhos antes do pai. `packages/web-integration/src/puppeteer/page-ownership.ts`
- **Detalhe que importa:** hoje o Kikito trata janela sem aba própria como sem dono; esta regra fecha essa brecha. `noopener` tira o vínculo e precisa de outro critério.

## Ressalvas
- O cache não confere se a ação teve efeito. Um clique que não faz nada passa como sucesso, a menos que um passo seguinte falhe.
- O plano que falha no meio é refeito a partir da página no estado em que ficou; ações já feitas podem se repetir.
- Os XPaths atravessam iframes da mesma origem, não os de outro site.
- O cache de plano depende do adaptador do modelo: quando ele não o aceita, o de localização também é desligado para aquela tarefa.
