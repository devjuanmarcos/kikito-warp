# infi-pc/locatorjs

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 1826 em 2026-12-25 |
| Último push | 2026-11-01 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript, Solid, extensão de navegador e pacote |
| Windows | parcial: trata caminhos `C:/` (`packages/runtime/src/adapters/react/sourceMapResolver.ts`); uso não testado |

## O que é
Clique com tecla modificadora que abre o código do elemento no editor. É o único do lote com leitores para React, Vue e Svelte que funcionam sem plugin de build.

## Como funciona
1. A página é sondada para achar qual framework deixou dados de desenvolvimento (`packages/runtime/src/adapters/adapterSelection.ts`).
2. O leitor do framework devolve arquivo, linha e componente.
3. Em React 19 e Next, uma sequência de tentativas traduz a posição servida (`packages/runtime/src/adapters/react/clickSourceResolver.ts`).
4. O resultado abre o editor ou vira texto para o agente (`packages/runtime/src/functions/buildPrompt.ts`).

## Respostas às perguntas

**O que funciona sem plugin, com servidor de desenvolvimento:**

| Framework | De onde vem | O que dá | Arquivo |
|---|---|---|---|
| React até 18 | `_debugSource` | arquivo, linha, coluna | `packages/runtime/src/adapters/react/findDebugSource.ts` |
| React 19 | `_debugStack` e mapa de fonte | arquivo e linha, após tradução | `packages/runtime/src/adapters/react/clickSourceResolver.ts` |
| Next com componente de servidor | `_debugInfo` e rotas internas do Next | arquivo e linha | `packages/runtime/src/adapters/react/clickSourceResolver.ts` |
| Vue 3 | `__vueParentComponent.type.__file` | arquivo e nome; linha sempre 1 | `packages/runtime/src/adapters/vue/vueAdapter.ts` |
| Svelte | `__svelte_meta.loc` | arquivo, linha, coluna | `packages/runtime/src/adapters/svelte/svelteAdapter.ts` |
| Angular | não há leitor | nada | — |

Em página de produção esses dados não existem, e sobra o seletor.

**Texto entregue.** Modelo com arquivo, linha, componente, árvore de até 8 nomes e HTML de até 1500 caracteres (`packages/runtime/src/functions/buildPrompt.ts`). O padrão pode ser trocado pela pessoa.

**Shadow DOM.** Trocam `attachShadow` para registrar também raízes fechadas (`packages/shared/src/shadowRootRegistry.ts`).

## O que aproveitar no Kikito

### Leitor de pilha que aceita os endereços reais
- **O que a pessoa ganha:** arquivo certo também em Next e em pastas com parênteses.
- **Como fizeram:** um leitor só, que corta linha e coluna pela direita e aceita `about://React/Server/`, `webpack-internal:///` e `file:///`. `packages/runtime/src/adapters/react/stackFrame.ts`
- **Detalhe que importa:** a expressão da seta lida em 2026-12-25 para no primeiro `)`. O caminho `/src/(auth)/Login.tsx` sairia cortado em `/src/(auth`.

### Ignorar quadros internos por marca, não por lista de pacotes
- **O que a pessoa ganha:** não recebe o próprio React como origem.
- **Como fizeram:** `node_modules`, `jsx-dev-runtime`, `react-dom` e `react_stack_bottom_frame`. `packages/runtime/src/adapters/react/stackFrame.ts`
- **Detalhe que importa:** a lista antiga por nome deixava passar o executor de JSX, conforme o comentário do código.

### Conferir a base da linha no Svelte
- **O que a pessoa ganha:** cai na linha certa, não na de cima.
- **Como fizeram:** somam 1 à linha e à coluna. `packages/runtime/src/adapters/svelte/svelteAdapter.ts`
- **Detalhe que importa:** a seta usa `loc.line` sem somar. A base pode mudar entre Svelte 4 e 5 (não confirmado); testar nas duas versões antes de corrigir.

### Falha é falha, nunca endereço compilado
- **O que a pessoa ganha:** o agente não abre `webpack-internal` achando que é arquivo.
- **Como fizeram:** sem mapa, devolvem nulo e tentam a próxima forma. `packages/runtime/src/adapters/react/sourceMapResolver.ts`
- **Detalhe que importa:** antes devolviam o endereço compilado, e isso parava a busca cedo.

### Cache curto e prazo total
- **O que a pessoa ganha:** linha certa logo após editar, sem espera longa.
- **Como fizeram:** mapas valem 5 s e a resolução toda tem 4 s. `packages/runtime/src/adapters/react/sourceMapResolver.ts`
- **Detalhe que importa:** o endereço do módulo não muda na troca a quente; cache longo dá linha velha.

## Ressalvas
- Vue 2 não é coberto pelo leitor lido.
- Trocar `attachShadow` só pega raízes criadas depois da injeção. Por CDP, exige rodar antes do documento e altera a página; não vale para uma seta ligada por clique.
- O leitor de mapa adivinha `arquivo.js.map`. O Onlook lê `sourceMappingURL`, que cobre também o mapa embutido do Vite; preferir esse.
- As rotas do Next são internas e podem mudar entre versões.
