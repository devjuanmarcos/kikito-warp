# louislam/dockge

| Campo | Valor |
|---|---|
| Área | ambientes |
| Estrelas | 25043 em 2026-12-24 |
| Último push | 2026-10-23 (1.5.0) |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript (Node) e Vue; chama o `docker compose` por pty |
| Windows | não: o README marca Windows como "will be supported later" |

## O que é
Gerenciador web de pilhas compose que mantém os arquivos no disco como fonte da verdade.

## Como funciona
Cada pasta em "stacks" com um compose vira uma pilha; o estado vem de `docker compose ls --all --format json` (`backend/stack.ts`), inclusive pilhas criadas fora dele. Toda ação é um comando `docker compose` mostrado ao vivo num terminal (`backend/terminal.ts`).

## O que aproveitar no Kikito

### Painel Docker agrupado por projeto compose
- **O que a pessoa ganha:** sobe, para, reinicia, atualiza ou derruba a pilha inteira, ou um serviço só.
- **Como fizeram:** `backend/stack.ts` (`deploy`, `start`, `stop`, `restart`, `down`, `update`, `startService`); estado por serviço com `compose ps --format json`, preferindo `Health` a `State`.
- **Detalhe que importa:** a saída do `ps` pode ser uma linha por objeto ou um vetor, e o código trata os dois. `update` faz `pull` e só recria se a pilha estava rodando. `startService` não repassa os `--env-file` das outras ações: erro a não repetir.

### Logs combinados do compose
- **O que a pessoa ganha:** todos os serviços numa só janela.
- **Como fizeram:** terminal com `docker compose logs -f --tail 100` (`joinCombinedTerminal` em `backend/stack.ts`).
- **Detalhe que importa:** quase sem código, porque o compose já prefixa e colore. O terminal fecha sozinho quando ninguém está olhando e guarda um anel de 100 pedaços (`backend/utils/limit-queue.ts`).

### Consumo por contêiner
- **O que a pessoa ganha:** CPU, memória, rede e disco ao lado de cada serviço.
- **Como fizeram:** `docker stats --format json --no-stream` a cada 5 s (`backend/dockge-server.ts`, `frontend/src/pages/Compose.vue`, `frontend/src/components/DockerStat.vue`).
- **Detalhe que importa:** pedir só com o painel aberto e agendar o próximo depois da resposta, para não empilhar.

### Editor de compose que não destrói o arquivo
- **O que a pessoa ganha:** editar por formulário ou texto sem perder comentários, com erro de YAML na hora.
- **Como fizeram:** `frontend/src/pages/Compose.vue` valida a cada mudança; `copyYAMLComments` e `envsubstYAML` em `common/util-common.ts` preservam comentários e mostram o valor com o `.env` aplicado. `x-dockge.urls` vira links clicáveis.
- **Detalhe que importa:** o erro de YAML só aparece após uma pausa, para não piscar durante a digitação.

### "docker run" vira compose
- **O que a pessoa ganha:** colar o comando de um README e ganhar o serviço pronto.
- **Como fizeram:** biblioteca `composerize` em `backend/socket-handlers/main-socket-handler.ts`.
- **Detalhe que importa:** remove a primeira linha (`name:`).

## Ressalvas
Excluir uma pilha faz `down --remove-orphans` e apaga a pasta inteira (`delete` em `backend/stack.ts`). O modelo de pilha nova é um nginx fixo dentro de `frontend/src/pages/Compose.vue`; o uso de `extra/templates/` não foi confirmado. Nada foi executado.
