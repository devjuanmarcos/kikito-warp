# bug0inc/qa-agent

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 1362 em 2026-12-25 |
| Último push | 2026-09-25 |
| Licença | FSL-1.1-ALv2 (Functional Source License) · só a ideia |
| Stack | TypeScript, Playwright, Vercel AI SDK, Redis |
| Windows | não confirmado: a pasta padrão de vídeo é `/tmp/passmark-recordings` (`src/constants.ts`) |

## O que é
Biblioteca de testes, chamada Passmark no código, em que cada passo é uma frase. O modelo resolve o passo na primeira vez; depois roda o localizador guardado. É pequena e mostra bem a diferença entre "o elemento existe" e "a ação funcionou".

## Como funciona
O passo fica no Redis com a chave `step:<fluxo>:<descrição>` (`src/index.ts`). O registro tem quatro campos: `action`, `locator` do Playwright, `description` e `value`.

**Repetir.** O caminho está em `src/index.ts`:
1. no primeiro passo, espera a página parar de mudar por 3 s;
2. tira o retrato de acessibilidade;
3. executa a ação guardada, com até 5 s;
4. espera 500 ms sem mudanças, limitado a 5 s;
5. tira outro retrato. Se for igual, a ação não teve efeito e conta como falha.

**Consertar.** Qualquer erro entrega o passo ao modelo, com até 25 rodadas e 180 s (`src/constants.ts`). Só aquele passo volta ao modelo; o seguinte tenta o cache outra vez.

**Quando grava.** Só se o modelo resolveu com uma única ação. Também não grava se o localizador contém um valor dos dados do passo (`src/tools.ts`).

**Quando ignora.** Na nova tentativa de um teste que falhou, tudo vai pelo modelo. Há opção para a execução inteira e para um passo.

## O que aproveitar no Kikito

### Conferir o efeito, não só o clique
- **O que a pessoa ganha:** botão que não respondeu aparece como falha, e o agente não segue por engano.
- **Como fizeram:** compara a árvore de acessibilidade antes e depois. `src/utils/index.ts`
- **Detalhe que importa:** retrato igual não é sempre falha: copiar, baixar, abrir outra aba ou preencher com o mesmo valor podem não mudar a árvore. No Kikito, devolver "nada mudou" como aviso e somar pedido de rede, aba nova, download e valor do campo.

### Guardar só o passo simples
- **O que a pessoa ganha:** a repetição é previsível; o que exigiu tentativa e erro não vira receita.
- **Como fizeram:** leitura e parada não contam; sobrando mais de uma ação, não grava. `src/index.ts`
- **Detalhe que importa:** falta apagar o registro antigo. Se o conserto precisa de duas ações, nada é gravado e o passo vencido falha de novo em toda execução. No Kikito, falha confirmada deve marcar o registro como vencido.

### Localizador preso ao dado não serve
- **O que a pessoa ganha:** o fluxo gravado com o cliente "Ana" funciona com o cliente "Bia".
- **Como fizeram:** se o localizador contém o valor usado, não grava. `src/tools.ts`
- **Detalhe que importa:** o valor do passo atual tem prioridade sobre o guardado. Valor secreto precisa de regra própria: aqui `value` vai para o Redis como texto.

### Desistir do cache depois da falha
- **O que a pessoa ganha:** a segunda tentativa é de verdade, e não repete o mesmo erro.
- **Como fizeram:** a nova tentativa do Playwright ignora o cache inteiro. `src/index.ts`
- **Detalhe que importa:** separar "não achei o elemento" de "agi e não mudou". No segundo caso, repetir pode enviar duas vezes; o Kikito deve olhar a página antes.

## Ressalvas
- A licença proíbe uso concorrente e muda para Apache no futuro; o texto está em `LICENSE.md`. Não copiar código.
- A chave não tem endereço, versão nem projeto. Dois projetos com o mesmo fluxo e a mesma frase no mesmo Redis se misturam.
- Não vi prazo de validade para os passos em `src/index.ts`; o prazo de 24 h em `src/constants.ts` é dos valores globais.
- O localizador guardado vira código executado por `new Function` (`src/utils/index.ts`). Quem escreve no Redis executa código no processo do teste. O passo do Kikito deve ser dado (ação e alvo), nunca código.
- Ao abrir uma aba nova, o gerente troca o foco para ela automaticamente (`src/utils/tab-manager.ts`). Ele ouve o contexto inteiro, então dois agentes no mesmo contexto se atrapalhariam.
- As esperas de estabilidade somam pelo menos 3 s no primeiro passo e 500 ms por ação; é caro para uso interativo.
