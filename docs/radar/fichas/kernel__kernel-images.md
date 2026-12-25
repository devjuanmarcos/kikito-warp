# kernel/kernel-images

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 1204 em 2026-12-25 |
| Último push | 2026-12-23 |
| Licença | Apache-2.0 · pode adaptar código, citando a origem |
| Stack | Go (servidor), TypeScript (executor), Chromium em contêiner ou máquina leve |
| Windows | não: imagens Linux; os controles de processo ficam em arquivos `_linux.go` |

## O que é
As imagens de navegador na nuvem da Kernel. Uma máquina tem um Chromium, e um servidor em Go o oferece por API. É o desenho mais próximo do Kikito entre os de nuvem: um navegador, vários executores com nome, cada um preso à sua aba.

## Como funciona
`server/cmd/api/api/playwright_executors.go` guarda os executores:
- cada um tem processo próprio, uma aba própria e uma fila de um lugar;
- chamadas em executores diferentes correm juntas; no mesmo, uma por vez;
- há no máximo 8 com nome. O nono recebe erro com a lista dos atuais, e nada é despejado;
- o executor `default` não tem aba: usa a que estiver ativa.

A aba nasce por `Target.createTarget` com `background: true` no contexto padrão (`server/lib/cdpclient/cdpclient.go`). Ela não toma o foco e divide os cookies com as outras.

**Queda.** O servidor, e não o processo, guarda o `targetId`. Se o processo morre, o próximo assume a mesma aba. Se a aba foi fechada, o executor responde sem ter rodado nada, e só por isso é seguro abrir outra e repetir.

**Tempo.** O padrão do executor é 60 s (`server/runtime/playwright-daemon.ts`). O servidor espera 5 s a mais para que o próprio executor conte que venceu. Sem resposta, mata o processo e troca na próxima chamada.

**Reinício do navegador.** O proxy CDP só anuncia o endereço novo depois que o navegador responde a `Browser.getVersion` (`server/lib/devtoolsproxy/restart.go`).

## O que aproveitar no Kikito

### Raia por agente
- **O que a pessoa ganha:** muitos agentes trabalham juntos; chamadas do mesmo agente nunca se embaralham.
- **Como fizeram:** fila de um lugar por executor, sem trava geral durante a execução. `server/cmd/api/api/playwright_executors.go`
- **Detalhe que importa:** quem desiste enquanto espera sai da fila sem executar. No Kikito, a raia deve ser por aba, pois um agente pode ter várias.

### Aba registrada antes do uso
- **O que a pessoa ganha:** nenhuma aba perdida quando um agente cai no meio.
- **Como fizeram:** o gerente abre a aba, grava o `targetId` e só depois entrega ao processo. Ao encerrar, para os processos e depois fecha as abas, com prazos separados. `server/cmd/api/api/playwright_executors.go`
- **Detalhe que importa:** com um prazo só, processos lentos gastariam o tempo de fechar as abas.

### Repetição automática só quando nada rodou
- **O que a pessoa ganha:** aba fechada por engano se resolve sozinha, sem risco de enviar duas vezes.
- **Como fizeram:** `tab_missing` é resposta própria, dada antes de executar; só ela autoriza abrir outra aba e repetir. `server/runtime/playwright-daemon.ts`
- **Detalhe que importa:** aba que existe mas ainda não apareceu é outro caso: reconecta e pede para tentar de novo, sem abrir uma segunda.

### Chave contra pedido duplicado
- **O que a pessoa ganha:** o agente pode repetir um pedido sem resposta e recebe o resultado do primeiro.
- **Como fizeram:** chave mais a impressão SHA-256 dos parâmetros; a mesma chave com outro pedido é recusada. Resultados ficam 10 min. `server/cmd/api/api/idempotency.go`
- **Detalhe que importa:** se todos que esperavam saem, a tarefa continua por 10 s e depois é cancelada. Limites: 16 resultados e 32 pedidos pendentes. Só guarda quando sabe que o código rodou.

### Limite que explica e não despeja
- **O que a pessoa ganha:** ninguém perde a aba porque outro agente chegou.
- **Como fizeram:** no teto, o erro traz os executores e como apagar um. `server/cmd/api/api/playwright_executors.go`
- **Detalhe que importa:** a lista tem ocupado, último uso e endereço, o bastante para o agente escolher. Um executor cujo processo não chegou a iniciar devolve a vaga.

### Navegador pronto é o que responde
- **O que a pessoa ganha:** depois de um reinício, o agente não se liga ao navegador antigo.
- **Como fizeram:** compara o endereço anterior, testa o novo com um comando CDP e ignora anúncio velho do registro. `server/lib/devtoolsproxy/restart.go`
- **Detalhe que importa:** vale para o Kikito, que acha a porta por `DevToolsActivePort`: esse arquivo pode sobrar de uma execução anterior.

## Ressalvas
- Oito executores custam oito processos Node com Playwright. O Kikito já fala CDP direto; copiar a regra, não o processo por executor.
- Os executores com nome dividem cookies e login. Isolar contas exige outro contexto, que este código não cria.
- Depois de um tempo esgotado, o executor corta a conexão com o navegador para o código abandonado parar. Isso não desfaz o que já foi feito na página.
- Escala a zero depende da nuvem Unikraft (`server/lib/scaletozero/scaletozero.go`) e não se aplica ao Kikito.
- O limite de 8 é fixo no código; não encontrei medição que o justifique.
