# onlook-dev/onlook

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 28669 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | Apache-2.0 · pode adaptar código citando origem |
| Stack | TypeScript, Electron, servidor MCP |
| Windows | parcial: há código próprio para instalação no Windows (`apps/studio/src/main/mcp/windows-app-installs.ts`); uso não testado |

## O que é
Aplicativo de design que mostra o projeto rodando numa tela infinita e liga cada elemento ao código. Não usa plugin no projeto: lê a página por CDP e resolve o arquivo do lado de fora, como o Kikito pode fazer.

## Como funciona
1. O script da página desenha a moldura e guarda provas do elemento: caminho, classes, texto e HTML (`apps/studio/src/preload/guest.ts`, `apps/studio/src/preload/guest-evidence.ts`).
2. O processo principal avalia um leitor na página, que devolve componente e quadros de pilha (`apps/studio/src/main/code/mapper/reader.ts`).
3. Cada quadro vira endereço, linha e coluna (`apps/studio/src/main/code/mapper/stack.ts`).
4. O módulo e o mapa de fonte são baixados fora da página, e a posição é traduzida (`apps/studio/src/main/code/mapper/sources.ts`).
5. O resultado só vale se o arquivo existir na pasta do projeto (`apps/studio/src/main/code/mapper/pipeline.ts`).

## Respostas às perguntas

**React 18.** `_debugSource` já traz arquivo, linha e coluna.

**React 19.** `_debugStack` traz a posição no módulo servido, não no arquivo. Só o mapa devolve a linha certa. No Vite o mapa vem dentro do módulo; nos outros, em arquivo ao lado.

**Sem pilha.** Procura o nome do componente no projeto; depois, texto e classes do elemento. Sem React, sobra só essa busca.

**Certeza.** `apps/studio/src/main/code/mapper/grade.ts` dá três graus:

| Grau | Quando |
|---|---|
| exato | a pilha do próprio elemento |
| provável | pilha de um componente acima, busca por nome, ou arquivo mudado depois |
| palpite | busca por texto e classes, ou mais de um candidato |

**Entrega.** O MCP responde o que está selecionado: seletor, etiqueta, texto, 300 caracteres de HTML, arquivo, linha, coluna, componente e certeza. Quando não acha, diz o motivo em frase (`apps/studio/src/main/mcp/selection.ts`).

**Vários elementos.** Shift soma ou tira; o modo continua ligado até Escape, o botão ou o envio.

## O que aproveitar no Kikito

### Traduzir a linha fora da página
- **O que a pessoa ganha:** arquivo e linha certos em React 19 com Vite, sem plugin.
- **Como fizeram:** baixam o módulo, leem `sourceMappingURL` e traduzem. `apps/studio/src/main/code/mapper/sources.ts`
- **Detalhe que importa:** a coluna do V8 começa em 1 e a do mapa em 0. A página escolhe o endereço, então eles só aceitam endereço local e mapa da mesma origem, recusam redirecionamento e cortam em 16 MB.

### Conferir o arquivo no disco
- **O que a pessoa ganha:** o agente nunca recebe um caminho que não existe.
- **Como fizeram:** testam as grafias possíveis e mantêm a que existe dentro do projeto. `apps/studio/src/main/code/mapper/pipeline.ts`
- **Detalhe que importa:** o caminho vem codificado: espaço chega como `%20`. A seta lida em 2026-12-25 não decodifica e não confere.

### Dizer o quanto se sabe
- **O que a pessoa ganha:** o agente confirma um palpite antes de editar.
- **Como fizeram:** grau de certeza e motivo da falha no texto entregue. `apps/studio/src/main/mcp/selection.ts`
- **Detalhe que importa:** "página de produção" e "elemento sumiu" pedem ações diferentes.

### Recusar evento forjado pela página
- **O que a pessoa ganha:** um site não consegue escolher algo no lugar dela e escrever no terminal.
- **Como fizeram:** só aceitam evento com `isTrusted`. `apps/studio/src/preload/guest.ts`
- **Detalhe que importa:** a seta lida em 2026-12-25 não testa isso em `pointerup` nem em `keydown`. Entrada enviada por CDP continua confiável.

### Seleção consultável pelo agente
- **O que a pessoa ganha:** pode dizer "arrume isto" sem colar nada.
- **Como fizeram:** a ferramenta `get_view` do MCP relata a seleção atual. `apps/studio/src/main/mcp/selection.ts`
- **Detalhe que importa:** elemento que sumiu volta marcado como `gone`, e há 30 s para resolver todos.

## Ressalvas
- O leitor acha o elemento por seletor no documento principal. Não vi descida por shadow DOM nem por iframe no trecho lido.
- O caminho do elemento é só posição (`nth-of-type`), porque classes geradas mudam a cada compilação. É preciso na hora, mas quebra quando a lista muda.
- Vue, Svelte e Angular não têm leitor próprio; caem na busca por texto.
- Com DevTools aberto no mesmo quadro, a leitura do Onlook é recusada. No Kikito, conexões CDP separadas evitam esse caso (não confirmado).
- Não vi na árvore plugin de build que marque elementos; a ligação com o código é toda por leitura da página.
