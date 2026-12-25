# stagewise-io/stagewise

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 6839 em 2026-12-25 |
| Último push | 2026-12-17 |
| Licença | AGPL-3.0 · só a ideia |
| Stack | TypeScript, Electron, CDP pelo depurador do Electron |
| Windows | não confirmado no código lido |

## O que é
Ambiente de programação com agentes e navegador embutido. A seleção de elemento é feita por CDP, no próprio navegador. É o desenho mais parecido com o do Kikito.

## Como funciona
1. Uma camada da interface, fora da página, recebe mouse, roda e clique (`apps/browser/src/ui/components/dom-context-selector/selector-canvas.tsx`).
2. A coordenada vai ao processo principal, que pergunta ao navegador qual nó está ali, com `DOM.getNodeForLocation` (`apps/browser/src/backend/services/window-layout/selected-element-tracker/index.ts`).
3. A resposta traz `backendNodeId` e `frameId`. O nó é resolvido no mundo isolado daquele quadro, onde a moldura é desenhada (`apps/browser/src/web-content-preload/components/hovered-element-tracker.tsx`).
4. Os dados comuns saem do mundo isolado; os do React saem do mundo principal (`apps/browser/src/backend/services/window-layout/selected-element-tracker/react-component-tracker.ts`).

## Respostas às perguntas

**Marcação sem quebrar a página.** O clique nunca chega à página, porque a camada está fora dela. A moldura é só visual, atualizada cerca de 10 vezes por segundo.

**Iframes.** O navegador diz o quadro. A posição na janela é somada subindo os quadros, com `DOM.getFrameOwner` e `DOM.getBoxModel`. O arquivo lido não anexa alvos separados, então iframe de outro processo não fica provado.

**Componente.** Cadeia de nomes pelo fiber, incluindo componentes de servidor por `_debugOwner`. Não vi arquivo e linha nesse leitor.

**O que é entregue.** Objeto grande: etiqueta, atributos, posição, XPath, texto, quadro, estilos calculados, pseudoelementos, pai, irmãos e filhos (`apps/browser/src/shared/selected-elements/index.ts`). Registra se havia `hover` ou `focus` na hora, para o agente não confundir com o estilo normal.

**Vários elementos.** Lista de selecionados, com moldura tracejada e distinta da do elemento sob o mouse.

## O que aproveitar no Kikito

### Perguntar ao navegador, não à página
- **O que a pessoa ganha:** aponta dentro de shadow DOM e de iframe.
- **Como fizeram:** `DOM.getNodeForLocation` e, com o nó, `DOM.resolveNode` no quadro certo. `apps/browser/src/backend/services/window-layout/selected-element-tracker/index.ts`
- **Detalhe que importa:** a seta lida em 2026-12-25 usa `document.elementsFromPoint` e para no hospedeiro do shadow e no iframe. A cobertura dela precisa sair do teste, senão o navegador devolve a própria cobertura.

### Dois mundos de JavaScript
- **O que a pessoa ganha:** a página não enxerga nem atrapalha a seta.
- **Como fizeram:** moldura no mundo isolado; só a leitura do framework no principal. `apps/browser/src/backend/services/window-layout/selected-element-tracker/index.ts`
- **Detalhe que importa:** `__reactFiber$`, `__vueParentComponent` e `__svelte_meta` não aparecem no mundo isolado. Rodar tudo lá perde o componente.

### Prender ao nó, e não ao seletor
- **O que a pessoa ganha:** o agente age no elemento exato, mesmo com seletor ambíguo.
- **Como fizeram:** guardam `backendNodeId`, `frameId` e aba. `apps/browser/src/shared/selected-elements/index.ts`
- **Detalhe que importa:** o número vale só enquanto o documento vive. O seletor continua necessário como reserva.

### Falha parcial ainda entrega
- **O que a pessoa ganha:** recebe o elemento mesmo quando a leitura do React falha.
- **Como fizeram:** cada etapa tem seu próprio tratamento e devolve o que já havia. `apps/browser/src/backend/services/window-layout/selected-element-tracker/index.ts`
- **Detalhe que importa:** navegação no meio destrói o contexto; é caso esperado, não erro na tela.

## Ressalvas
- AGPL-3.0: não copiar código. Os métodos de CDP são públicos e podem ser usados por conta própria.
- O objeto completo é grande demais para uma linha de terminal. Serve para uma ferramenta que o agente consulta.
- Um pedido CDP por movimento do mouse custa mais que o teste dentro da página; eles limitam a frequência.
- Não confirmei como o objeto é resumido no texto final do agente.
