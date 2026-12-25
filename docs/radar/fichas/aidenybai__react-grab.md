# aidenybai/react-grab

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 7793 em 2026-12-25 |
| Último push | 2026-12-11 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript, Solid na interface, `bippy` para ler o React |
| Windows | parcial: há leitor de área de transferência em PowerShell (`packages/cli/assets/read-clipboard.ps1`); uso não testado |

## O que é
Script de página que copia um elemento da tela em texto pronto para o agente. É a referência mais madura para React sem plugin de build e a mais próxima da seta do Kikito.

## Como funciona
1. O hospedeiro é um `div` com shadow DOM, `position: fixed` e `pointer-events: none`, posto no `body` (`packages/react-grab/src/utils/mount-root.ts`). As molduras saem num `canvas` (`packages/react-grab/src/components/overlay-canvas.tsx`).
2. O alvo sai de `elementFromPoint`, descendo por shadow DOM aberto e iframe de mesma origem (`packages/react-grab/src/utils/get-deep-element-at-point.ts`).
3. O contexto vem do fiber: arquivo do elemento mais pilha de donos (`packages/react-grab/src/core/context.ts`).
4. O texto vai para a área de transferência em três formatos (`packages/react-grab/src/utils/copy-content.ts`). Um observador no terminal entrega ao agente (`packages/cli/src/commands/watch.ts`, `packages/cli/src/commands/pull.ts`).

## Respostas às perguntas

**Texto entregue.** Uma referência por elemento, em linha única, entre colchetes. Montado a partir do código, fica assim:

```
[<button type="submit">Salvar</button> in SaveButton (at src/ui/save.tsx) in Form (at src/form.tsx) key: 42 selector: ...]
```

- Prévia do HTML: até 8 atributos, valor comum até 15 caracteres, valor que identifica até 120, texto até 100 (`packages/react-grab/src/constants.ts`).
- Três linhas de código do projeto por padrão. Biblioteca aparece só pelo nome do pacote e não gasta essa cota; teto de 20.
- O seletor entra quando não há arquivo confiável, ou quando é um seletor semântico útil.

**Linha do arquivo.** Só é escrita em projeto Next, onde o servidor de desenvolvimento traduz a posição. Fora dele vai só o caminho: o comentário do código diz que Vite dá números pouco confiáveis.

**React 19 e Next.** Quadros de componente de servidor são traduzidos por `POST /__nextjs_original-stack-frames` (`packages/react-grab/src/core/next-server-frames.ts`).

**Vários elementos.** Clique com Shift ou arrasto por amostragem de pontos (`packages/react-grab/src/utils/get-elements-in-drag.ts`). Uma linha por elemento, sem repetição.

**Comentário.** O pedido escrito pela pessoa vai antes das referências (`packages/react-grab/src/core/copy.ts`).

## O que aproveitar no Kikito

### Subir até o elemento que o React conhece
- **O que a pessoa ganha:** apontar um ícone ou HTML injetado ainda dá o componente.
- **Como fizeram:** `findNearestFiberElement` sobe pelos pais, atravessando shadow DOM. `packages/react-grab/src/core/context.ts`
- **Detalhe que importa:** a seta lida em 2026-12-25 só olha o próprio elemento e desiste. Vale o mesmo para Vue e Svelte.

### Cadeia curta de donos, não um componente só
- **O que a pessoa ganha:** ao apontar um botão do design system, o agente vai à tela que o usa, não a `button.tsx`.
- **Como fizeram:** até três quadros do projeto; interface compartilhada e biblioteca não gastam a cota. `packages/react-grab/src/core/context.ts`
- **Detalhe que importa:** sem separar projeto de pacote, a cadeia vira ruído de `node_modules`.

### Lista de nomes internos a ignorar
- **O que a pessoa ganha:** não recebe `SegmentViewNode` ou `InnerLayoutRouter` como componente.
- **Como fizeram:** listas para Next, React, Motion e sufixos como `.Provider`. `packages/react-grab/src/utils/is-useful-component-name.ts`
- **Detalhe que importa:** componente de servidor não tem fiber de função; subir sem filtro cai nesses nomes.

### Chave do item de lista
- **O que a pessoa ganha:** o agente sabe qual das 30 linhas iguais foi apontada.
- **Como fizeram:** `key` do fiber mais próximo que tenha irmãos com chave, cruzando no máximo um componente. `packages/react-grab/src/core/context.ts`
- **Detalhe que importa:** subir mais pega `key` de rota ou de transição.

### Congelar o que some ao passar o mouse
- **O que a pessoa ganha:** consegue apontar menu suspenso e dica de tela.
- **Como fizeram:** copiam o estilo de `:hover` e `:focus` para o elemento antes de cobrir a página. `packages/react-grab/src/utils/freeze-pseudo-states.ts`
- **Detalhe que importa:** pausar o React (`packages/react-grab/src/utils/freeze-updates.ts`) mexe em partes internas, e o próprio código chama isso de frágil. Não copiar essa parte.

## Ressalvas
- Pôr `div` direto no `html` durante a hidratação causa erro no Next, segundo `mount-root.ts`. A seta usa `documentElement`; o risco existe só se for ligada antes de a página terminar de carregar.
- Nomes e pilha de donos exigem a instrumentação do `bippy` ativa; sem ela o código devolve pilha vazia. O arquivo do próprio elemento (`getSource`) não depende dela. No Kikito, ler `_debugStack` e `return` direto do fiber evita essa dependência.
- Iframe de outra origem não é atravessado.
- Vue, Svelte e Angular não são cobertos.
- Entregar pela área de transferência apaga o que a pessoa tinha copiado. O Kikito já escreve direto no terminal, o que é melhor.
