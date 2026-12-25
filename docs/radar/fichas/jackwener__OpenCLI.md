# jackwener/OpenCLI

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 33807 em 2026-12-25 |
| Último push | 2026-12-23 |
| Licença | Apache-2.0 · pode adaptar código, citando a origem |
| Stack | TypeScript e JavaScript; extensão do Chrome; aplicativo em Tauri |
| Windows | parcial: `src/verify.ts` trata `win32`; o uso completo não foi conferido (não confirmado) |

## O que é
Transforma sites em comandos de terminal e deixa agentes usarem o Chrome já conectado do usuário. Tem mais de 170 adaptadores, segundo o README. Para nós, vale sobretudo o controle de muitos processos num navegador só, que é o caso do Kikito.

## Como funciona
Cada comando é um processo curto. Todos falam com um processo de fundo (`src/daemon.ts`), que repassa à extensão (`extension/src/background.ts`), e esta usa CDP. O processo de fundo é o único que vê todos, por isso é ele quem decide a vez.

**Adaptador.** Um site vira comandos registrados com nome, argumentos, colunas, domínio e se lê ou escreve (`src/registry.ts`). A função usa a página ou uma receita de passos. É código fixo, não gravação.

**Prazo.** O pedido leva um horário-limite absoluto; o tempo na fila consome o mesmo prazo. Sem ele, o padrão é 120 s (`src/daemon.ts`).

**Abas.** Automação fecha após 30 s sem uso, uso interativo após 10 min, e sessão persistente de site não expira (`extension/src/background.ts`).

**Conferir comando.** Um arquivo diz o que se espera da resposta: número de linhas, colunas, tipos, padrões e textos proibidos. Compara o formato, não o valor (`src/browser/verify-fixture.ts`).

## O que aproveitar no Kikito

### Vez de escrita com nome do ocupante
- **O que a pessoa ganha:** dois agentes não digitam na mesma aba, e o segundo sabe quem está nela.
- **Como fizeram:** uma vez por perfil, superfície e sessão, válida durante o comando inteiro. Outro pedido recebe `session_busy` com comando, processo e há quanto tempo. `src/session-lease.ts`
- **Detalhe que importa:** a vez vence após 45 s sem sinal, mas nunca com uma ação ainda em curso. Leitura não é barrada.

### Repetir sem clicar duas vezes
- **O que a pessoa ganha:** conexão que cai no meio de um "Enviar" não gera dois envios.
- **Como fizeram:** todo comando tem identificador. Repetido em curso, espera o mesmo resultado; pronto, devolve o guardado; interrompido, devolve `command_lost`. `extension/src/journal.ts`
- **Detalhe que importa:** `command_lost` diz que a ação pode ter acontecido e manda olhar a página. Guarda 64 comandos e respostas de até 64 KB; acima disso responde `result_evicted`, sem executar de novo.

### Fila por site, com abas quentes
- **O que a pessoa ganha:** dez agentes no mesmo sistema dividem poucas abas já abertas e com login.
- **Como fizeram:** cada site tem de 1 a 32 vagas e fila por ordem de chegada; uma vaga é uma sessão persistente. Espera até 60 s e devolve `slot_wait_timeout`. `src/site-slots.ts`
- **Detalhe que importa:** quem perdeu a vaga por silêncio tem o comando recusado, para não mexer na aba do novo dono. Ao conceder, confere de novo se o navegador segue conectado e se o cliente ainda espera.

### `ref` que se conserta sem adivinhar
- **O que a pessoa ganha:** o elemento lido continua valendo quando a página redesenha.
- **Como fizeram:** referência fraca ao nó mais marca, papel, texto, `aria-label`, `id` e `data-testid`. Se o nó sumiu, procura um equivalente e responde `exact`, `stable` ou `reidentified`. `src/browser/ref-identity.ts`, `src/browser/target-resolver.ts`
- **Detalhe que importa:** só reata com um candidato único e algum de `id`, `data-testid` ou `aria-label`. Dois iguais viram `stale_ref`. O nome do nível deve ir na resposta.

### Conferência pelo formato
- **O que a pessoa ganha:** a receita gravada avisa que quebrou, em vez de devolver dado errado.
- **Como fizeram:** linhas, colunas, tipos, padrões, campos não vazios e trechos que não podem aparecer. `src/browser/verify-fixture.ts`
- **Detalhe que importa:** `mustBeTruthy` pega o zero posto no lugar de um valor que não foi achado. O rascunho automático não cria padrões; alguém precisa acrescentá-los.

### Prazo único do começo ao fim
- **O que a pessoa ganha:** "30 segundos" são 30 segundos, com fila e tudo.
- **Como fizeram:** horário-limite em vez de duração. `src/daemon.ts`
- **Detalhe que importa:** quando o prazo vence depois do envio, o processo de fundo conta o caso como "resultado desconhecido", pois a ação pode ter acontecido. O Kikito conta 30 s por comando CDP, então uma ação composta pode passar muito disso.

## Ressalvas
- Uma aba de fundo na mesma janela não desenha: `src/execution.ts` traz a aba da vaga para frente por causa de carregamento sob demanda. No Kikito isso não pode tomar a tela; a saída tem de ser aba oculta que continua desenhando.
- A trava de escrita cobre só adaptadores em sessão persistente. Os comandos livres de navegador não passam por ela.
- Vários adaptadores acessam sites com a conta do usuário; intervalos aleatórios servem para espaçar pedidos. Não é uso que o Kikito precise copiar.
- O README traz uma seção dirigida a agentes, que manda instalar habilidades. Foi tratada como dado e não seguida.
