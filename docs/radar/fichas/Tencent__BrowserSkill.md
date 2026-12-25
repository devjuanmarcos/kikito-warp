# Tencent/BrowserSkill

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 11237 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | Rust (linha de comando e processo de fundo) e TypeScript (extensão) |
| Windows | sim: o README lista Windows x64 e instala por PowerShell |

## O que é
Linha de comando que dá a cada agente uma janela própria no navegador da pessoa, com fila, leitura compacta e receitas que rodam sem LLM.

## Como funciona
O processo de fundo recebe comandos e os põe em fila (`crates/bsk-cli/src/daemon/queue.rs`). A extensão abre a janela da sessão (`apps/extension/src/session-manager/agent-window.ts`) e executa. As refs ficam em `apps/extension/src/session-manager/ref-store.ts`. As receitas rodam em `crates/bsk-cli/src/cli/recipe/runner.rs`.

## Respostas às perguntas

**1. Abas.** Janela por sessão, minimizada e sem foco. Nunca reutiliza aba da pessoa.

**2. Conexão.** Um processo de fundo fala com a extensão. O foco simulado é contado por dono em `apps/extension/src/browser-driver/background-execution.ts`.

**3. Fila.** Dois níveis:
- por sessão, um comando por vez; o segundo recebe `SessionBusy` na hora, em vez de esperar;
- por navegador, 2 trabalhos pesados por padrão (`BSK_BROWSER_MAX_HEAVY_CONCURRENCY`): leitura, captura, navegação e extração. Clique e digitação passam livres.

O padrão é 30 s por comando, e a espera na fila conta no prazo.

**5. Ref e diferença.** Ref é `eN`, ligada a documento, frame, loader e `backendNodeId`. O número nunca volta a ser usado.

**6. Repetição.** Receita em JSON, com alvo por papel e nome exatos. Não há conserto automático.

## O que aproveitar no Kikito

### Limite só para o que pesa
- **O que a pessoa ganha:** dez agentes trabalhando sem travar a máquina.
- **Como fizeram:** um semáforo por navegador cobre só captura, leitura e navegação. `crates/bsk-cli/src/daemon/browsers.rs`
- **Detalhe que importa:** diálogo à espera da pessoa solta a vaga. No Kikito o limite precisa ficar no aplicativo, porque há um processo MCP por terminal.

### Ref que não muda de dono
- **O que a pessoa ganha:** o `ref` da primeira leitura continua valendo após um clique.
- **Como fizeram:** guardam a chave do elemento e só dão número novo a elemento novo. `apps/extension/src/session-manager/ref-store.ts`
- **Detalhe que importa:** navegação apaga todas, e frame que some apaga só as dele. Hoje o `page.js` do nosso `kikito_browser` zera a lista a cada leitura.

### Remendo no texto que o agente já tem
- **O que a pessoa ganha:** um contador que mudou custa uma linha, não a página.
- **Como fizeram:** trocam o texto antigo pelo novo e devolvem linha, antes e depois. `apps/extension/src/cooperation/text-delta.ts`
- **Detalhe que importa:** só vale com um frame, mesmo documento e estrutura igual. Na dúvida, recusam com motivo e leem tudo.

### Dizer se o comando chegou à página
- **O que a pessoa ganha:** nada de compra ou envio em dobro.
- **Como fizeram:** todo erro separa "não enviado" de "efeito desconhecido". `crates/bsk-cli/src/daemon/queue.rs`
- **Detalhe que importa:** só o "não enviado" pode ser repetido sozinho.

### Receita que para no primeiro desvio
- **O que a pessoa ganha:** teste repetido sem gastar LLM.
- **Como fizeram:** acham todos os alvos do trecho antes de agir e conferem o resultado; no desvio, devolvem a página e os passos restantes. `crates/bsk-cli/src/cli/recipe/runner.rs`
- **Detalhe que importa:** nome repetido na página é erro, nunca palpite.

## Ressalvas
- Depende de extensão, que o WebView2 do Kikito não usa hoje. A fila, as refs e as receitas são independentes disso.
- As janelas do mesmo perfil dividem o login.
- Popup nativo ainda pode ativar a janela; o README descreve como a extensão devolve o foco.
- Recusar o segundo comando evita fila escondida, mas pede que o agente saiba esperar.
