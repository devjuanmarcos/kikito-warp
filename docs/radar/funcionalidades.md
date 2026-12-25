# O que implementar no Kikito

Pesquisa de 24 projetos abertos em 2026-12-24, cruzada com o código do Kikito no mesmo dia (incluindo o que ainda não foi compilado nem commitado). A parte do navegador foi ampliada em 2026-12-25. As fichas estão em `fichas/`. "Falta" quer dizer que não foi encontrado procurando por nome, ação e tela.

Esforço: **P** cabe em uma sessão curta, **M** pede tela e testes próprios, **G** é um projeto com várias etapas.

## Fazer já

### 1. Uso e custo do Claude por projeto
- **O que é:** tokens e valor estimado por projeto, dia, sessão e modelo, lidos do disco, sem gastar nada.
- **Situação:** escrito em 2026-12-24 (`crates/kikito_conversation/src/usage/` e painel "Uso do Claude" em `local_workspace/usage/`); compila; o painel abre, falta ver com dados e rodar os testes do app.
- **Conferência (25/12/2026):** 35 conversas comparadas com o `cost-state` do Claude Code. Com os mesmos tokens, os preços coincidem, menos numa conversa com Opus 5.5 (o Claude Code registrou 5% a mais; causa não apurada). O total do `cost-state` não serve de gabarito: ele deixa de fora respostas que estão no histórico, ao que tudo indica quando o processo termina sem gravar. No trecho gravado por inteiro que foi conferido, os tokens de saída são idênticos (368.076).
- **Quem faz melhor:** ccusage, `rust/adapters/claude/src/dedupe.rs` e `usage_wire.rs`; desktop-cc-gui, `src-tauri/src/usage_stats/parsers/claude.rs` · MIT, pode adaptar.
- **Como ficaria:** módulo novo em `kikito_conversation` que lê os históricos, guarda até onde leu em cada arquivo e liga ao projeto pela pasta da sessão. Painel com barras por dia e tabela por projeto.
- **Cuidado:** a mesma resposta aparece em várias linhas e em vários arquivos; sem tirar repetição, o total infla. Modelo sem preço aparece "sem preço", nunca zero. Preços vêm da documentação oficial. Em plano por assinatura, o valor é equivalência, não cobrança.
- **Valor:** alto · **Esforço:** M

### 2. Busca em todas as conversas
- **O que é:** achar "onde resolvi aquilo" em qualquer sessão antiga do Claude e reabrir dali.
- **Situação:** escrito em 2026-12-24 (`crates/kikito_conversation/src/archive.rs` e painel "Conversas do Claude" em `local_workspace/archive/`), com busca direta em memória no lugar do SQLite, porque o texto somou só cerca de 3,4 MB; testes do módulo passando e lista vista na tela em 25/12/2026; falta conferir a busca.
- **Quem faz melhor:** desktop-cc-gui, `src-tauri/src/history/search.rs` · MIT.
- **Como ficaria:** índice em SQLite (já usado no projeto), atualizado só para arquivos alterados. Resultado mostra projeto, data e trecho; clicar abre um terminal com `claude --resume`.
- **Cuidado:** o índice por trechos ignora termos com menos de 3 letras; nesses casos a busca precisa ser direta.
- **Valor:** alto · **Esforço:** M. Divide o leitor com o item 1.

### 3. Continuar de um ponto antigo da conversa
- **O que é:** escolher uma mensagem e abrir uma conversa nova a partir dela; a original fica intacta.
- **Situação:** escrito em 2026-12-24 (`crates/kikito_conversation/src/fork.rs` e botão nas respostas do modo conversa); compila; falta rodar os testes do app e ver na tela.
- **Quem faz melhor:** desktop-cc-gui, `src-tauri/src/engine/fork/mod.rs`; happy, `packages/happy-cli/src/claude/utils/claudeSessionFork.ts` · MIT.
- **Como ficaria:** opção no botão direito da mensagem. Copia o começo do histórico para um arquivo novo e abre outra aba com `claude --resume`.
- **Cuidado:** volta só a conversa, não os arquivos; a tela precisa dizer isso. O formato do histórico não é contrato público do Claude Code e pode mudar.
- **Valor:** alto · **Esforço:** P a M

### 4. Reinício automático de serviço
- **O que é:** serviço do ambiente que cai volta sozinho, com limite de tentativas.
- **Situação:** escrito em 2026-12-24 (`reiniciar` em `ambientes.yaml`, `environments/run.rs`); compila; falta rodar os testes do app e ver na tela.
- **Quem faz melhor:** process-compose, `src/app/process.go` · Apache-2.0.
- **Como ficaria:** campo `reiniciar` em `ambientes.yaml` com limite e intervalo; padrão desligado. O cartão mostra "caiu 2 vezes".
- **Cuidado:** parada pedida pela pessoa nunca reinicia.
- **Valor:** médio · **Esforço:** P

### 5. Logs do ambiente numa janela só
- **O que é:** banco, API e front juntos, com nome colorido e filtro por serviço.
- **Situação:** escrito em 25/12/2026, compila; falta rodar os testes do app e ver na tela. O Kikito guarda o que cada serviço escreve com a hora em que chegou (`environments/logs.rs`) e junta numa tela, com cor, filtro por serviço, texto ou regex e "Só erros". Containers entram por `docker logs` enquanto a tela está aberta. Para agentes, `ambientes_logs` sem `service` junta todos.
- **Onde ficam os terminais:** desde 25/12/2026, fora da barra de abas. Clicar num ambiente da lista abre a subtela dele na área central (`environments/screen.rs` e `screen_render.rs`), com os serviços à esquerda, o terminal vivo do escolhido à direita e "Logs juntos" como mais um item. O terminal segue vivo com a subtela fechada e termina com o ambiente. Dá para parar um serviço só. Um ponto colorido no botão Ambientes e na linha do projeto avisa o estado. Escrito; falta compilar, rodar os testes e ver na tela.
- **Quem faz melhor:** process-compose, `src/cmd/logs.go` e `src/pclog/process_log_buffer.go`; dockge, `backend/stack.ts` · permitem adaptar.
- **Valor:** médio · **Esforço:** M

### Navegador para agentes, no lugar do Opera com Playwright
- **O que é:** cada agente abre, testa e fecha as próprias abas, em segundo plano, sem mudar o projeto nem a aba em que a pessoa está.
- **Situação:** a base foi escrita em 25/12/2026 (`crates/kikito_browser/` e `app/src/browser/`); falta passar nos testes do GitHub e ver na tela. Já vem: abertura em segundo plano com a página desenhada fora da tela; dono por aba, com recusa às abas de agentes de outros terminais; fechar só as próprias; tamanho, tema e user agent que duram; captura em várias larguras; vários passos numa chamada; comandos do DevTools, com `Target.*`, `Browser.*` e cookies bloqueados; clique pelo nome; links que abriam janela solta viram aba do mesmo dono.
- **Pesquisa:** 130 projetos triados em [navegador-triagem.md](navegador-triagem.md), 24 com ficha. Nenhum traz motivo para trocar o WebView2.
- **Escrito em 25/12/2026, falta ver na tela:** itens 1 a 7 da tabela, chamadas em paralelo e o Edge sem janela para testes em massa ([pesquisa](../pesquisa/navegador-rapido.md)). Na máquina do GitHub, 50 endereços locais com três passos levaram 10,3 s.
- **Página para o terminal:** a seta escolhe um ou vários elementos e escreve a referência na linha do Claude, sem enviar. Roda em mundo isolado e só aceita evento real (`app/src/browser/picker.js`). "Mostrar ao Claude", no botão direito da aba, manda a página inteira. Texto de página nunca vai para um shell.
- **Retirado:** o painel do Claude in Chrome. Ele só roda na barra lateral do Chrome, Edge ou Brave.

Lista do radar, em ordem de valor. Os textos abaixo da tabela descrevem o código de antes da entrega de 25/12/2026.

| # | O que fazer | Situação | Quem faz melhor | Esforço |
|---|---|---|---|---|
| 1 | Endereço do Playwright que só enxerga as abas do agente | escrito | playwriter, shuttle | M |
| 2 | `ref` que não troca de elemento | escrito | BrowserSkill, flashbrowse | P |
| 3 | Uma conexão por aba, que fica aberta | escrito | BrowserOS | M |
| 4 | Ação com horário-limite único e "resultado desconhecido" | escrito | OpenCLI, kernel-images | P a M |
| 5 | Limite de trabalho pesado somando todos os agentes | escrito | BrowserSkill, shuttle | M |
| 6 | Abas que fecham com o terminal | escrito | BrowserOS, shuttle | P |
| 7 | Ajustes na seta | escrito; falta iframe | react-grab, onlook, locatorjs | P a M |
| 8 | Memória menor nas abas escondidas | falta | Zephium | P |
| 9 | Passos gravados que rodam sem LLM | falta | midscene, chrome-agent, qa-agent | G |
| 10 | Login separado por agente | falta | Zephium, shuttle | M |

**1. Endereço por agente.** É o que aposenta o Opera, porque os scripts de Playwright continuam iguais.
- Filtrar a lista não basta: passam pela checagem de dono os comandos com `sessionId`, os eventos, as janelas abertas pela página, os iframes e o `/json/list`.
- O retransmissor responde ao `Target.setAutoAttach` e emite ele mesmo os `Target.attachedToTarget` das abas permitidas.
- Mensagem sem dono conhecido é recusada. O playwriter faz o contrário e mostra tudo.
- Recusar `Origin` de página, `Page.bringToFront` que tome a tela e `Storage.clearCookies`, que apaga o login de todos.
- Prova: `playwriter/src/cdp-relay.ts` (MIT) e `chrome/browser/shuttle/session_cdp_filter.cc` (BSD-3). A sequência com o Playwright comum não foi testada.

**2. `ref` estável.** Hoje `crates/kikito_browser/src/browser/page.js` zera a lista a cada leitura. Um número antigo pode acertar outro elemento, sem erro.
- Guardar o número por elemento num `WeakMap` e nunca reaproveitar. O contador fica no servidor MCP, porque o da página some ao navegar.
- Prova: `apps/extension/src/session-manager/ref-store.ts` (BrowserSkill, MIT) e `crates/flashbrowse-core/src/tree/action_ids.rs` (flashbrowse, Apache-2.0).
- É o menor esforço da lista e evita clique errado.

**3. Conexão que fica aberta.** Neste ramo, cada chamada faz duas consultas HTTP, abre um WebSocket e envia de dois a quatro comandos antes de agir (`find_session` e `acting_session`, em `browser.rs`). A outra sessão já guarda o endereço e o cliente HTTP, mas ainda abre um WebSocket por chamada.
- `watch.rs` já mantém uma conexão por aba: as ações podem ir por ela.
- Cada reconexão muda um número de época, e pedido da época antiga é recusado. Só a ideia: o BrowserOS é AGPL.
- Medir antes e depois com a bancada do MCP; o ganho não foi medido.

**4. Horário-limite.** Hoje são até 30 s por comando do DevTools, e uma ação envia vários.
- Um prazo só para a ação inteira, contando a fila.
- Repetir sozinho só quando é certo que nada foi enviado. Se o envio ocorreu, responder "resultado desconhecido, leia a página".
- Prova: `extension/src/journal.ts` (OpenCLI) e `server/cmd/api/api/playwright_executors.go` (kernel-images), os dois Apache-2.0.

**5. Limite global.** Há um processo MCP por terminal, então só o aplicativo vê todos os agentes.
- Limitar capturas e carregamentos simultâneos, não o número de abas. O shuttle usa 4 capturas; o BrowserSkill, 2 trabalhos pesados.
- Baixar o limite quando CPU ou memória apertam, com folga para voltar.

**6. Fim do terminal.** Fechar as abas do agente quando o terminal dele fecha, poupando a que está à mostra. Conferir de tempos em tempos, para pegar o que sobrou de uma queda.

**7. Seta.** Conferido em `app/src/browser/picker.js`, no ramo `build/2026-12-25`:
- não testa `isTrusted`: com a seta ligada, a página pode simular a escolha e pôr texto no terminal. Corrigir primeiro;
- não desce em shadow DOM nem iframe, e `page.js` já sabe descer;
- olha só o próprio elemento; deveria subir até o componente mais próximo e dar até três donos, para não parar em `button.tsx`;
- no React 19 a linha certa pede mapa de fonte. Sem ele, mostrar só o arquivo.

**8. Memória.** O Kikito já suspende a aba escondida (`lifecycle.rs`). Falta pedir a meta baixa de memória do WebView2 (`SetMemoryUsageTargetLevel`), desfeita ao mostrar a aba. Prova na ficha do Zephium; adaptar arquivo dele mantém a licença MPL-2.0.

**9. Passos gravados.** O agente testa uma vez e salva; depois o teste roda sem gastar tokens.
- Arquivo com ação, alvo e condição. Nunca código: o qa-agent executa o texto guardado, e isso é um risco.
- O alvo vale só se casar com um único elemento de mesmo papel e nome.
- Passo que falha volta ao agente. O resto do teste não é refeito, e o registro vencido é trocado.
- Depende dos itens 2 e 4.

**10. Login separado.** Dono de aba não separa cookies: dois agentes não testam dois usuários ao mesmo tempo. O WebView2 aceita vários perfis no mesmo processo. Falta provar que extensões e DevTools funcionam com perfis misturados.

**Depois destes:** várias larguras vivas lado a lado, como no Responsively (o Kikito mostra uma largura por vez e duas abas divididas).

**Não fazer:**
- trocar o WebView2 por CEF ou Chromium próprio: obriga a manter um navegador inteiro;
- navegador que esconde automação: driblar bloqueio de site não é o objetivo;
- grade em Docker ou nuvem: pesa numa máquina só e tira o login local;
- motor leve no lugar do WebView2: não confere visual. O moli tem versão para Windows e pode virar um segundo navegador de teste, se um dia faltar velocidade.

- **Valor:** alto · **Esforço:** P a G os itens de 8 a 10

## Depois

### 6. Agentes em paralelo, do começo ao fim
- **O que é:** cada agente numa cópia do projeto, com tela para comparar, juntar de volta e limpar sem perder nada.
- **Situação:** parcial. O Kikito cria a cópia (`app/src/tab_configs/session_config.rs`) e troca entre cópias (`context_chips/`); a etapa (a) foi escrita em 25/12/2026 e vista na tela: painel "Cópias do projeto" (`crates/kikito_copies/` e `local_workspace/copies/`), que guarda o não commitado em `refs/kikito/copias/` antes de apagar e recupera depois. A etapa (b) foi desenhada no artefato e escrita no mesmo dia: "Nova cópia" e "Preparar" trazem os arquivos ignorados (`.worktreeinclude` ou `.env`) e instalam as dependências num terminal. A etapa (c) também: "Comparar" mostra arquivos, commits e conflitos antes de qualquer mudança, "Juntar" faz o merge e "Desfazer" volta o projeto ao ponto anterior (`compare.rs` e `join.rs`). Testes do módulo passando; falta ver "Comparar" e "Juntar" na tela.
- **Quem faz melhor:** Paradev, `packages/host-service/src/runtime/git/save-uncommitted-changes.ts` · MIT; vibe-kanban, `crates/git/src/lib.rs` · Apache-2.0; cmux, cópia de `.env` e `node_modules` (só a ideia).
- **Etapas:** (a) lista das cópias com estado e limpeza segura; (b) preparar a cópia com `.env` e dependências; (c) comparar e juntar.
- **Cuidado:** antes de apagar, guardar o não commitado numa referência própria do Git; recusar se houver repositório dentro de repositório. No Windows, `git worktree remove --force` entra em junções e apaga a pasta de destino (visto em teste com o Git 2.51.2); por isso o Kikito apaga a pasta ele mesmo.
- **Valor:** alto · **Esforço:** G

### 7. Banco de dados no projeto
- **O que é:** ver tabelas e consultar o banco do projeto sem abrir outro programa; o agente também consulta, só leitura.
- **Situação:** parcial. As etapas (a) e (b) foram escritas em 25/12/2026 (`crates/kikito_database/`, painel "Banco de dados" em `local_workspace/database/` e ferramentas `banco_*` em `crates/kikito_browser/src/database.rs`). O Kikito acha a conexão nos `.env` do projeto e só a usa depois de a pessoa confirmar; endereço de fora ou arquivo de produção recebe aviso, e agentes só entram se forem liberados na tela. Testes e Clippy passaram no GitHub. Falta ver na tela e testar com bancos de verdade (Postgres, MySQL e MariaDB, com e sem TLS). A etapa (c) falta.
- **Quem faz melhor:** dbx, `crates/dbx-core/src/query/read_only_gate.rs` e `crates/dbx-sql-core/src/dml_preview_sql.rs` · Apache-2.0.
- **Etapas:** (a) Postgres e MySQL, só leitura, com limite de linhas; (b) ferramentas para agentes; (c) edição com prévia e selo de produção.
- **Cuidado:** na dúvida, a consulta é recusada. A trava por análise do SQL deve somar com transação só leitura no próprio banco.
- **Valor:** alto · **Esforço:** G

### 8. Desfazer no Git
- **O que é:** voltar commit, merge, reset, rebase ou troca de ramo, inclusive feitos por agente no terminal.
- **Situação:** escrito em 25/12/2026: a seção "Movimentos da branch" lista o que mudou a branch atual e volta para antes de cada item com `git reset --keep`, que recusa em vez de perder o que está sem commit (`app/src/local_git/movements.rs`). Falta ver na tela. Troca de ramo não entra na lista.
- **Quem faz melhor:** lazygit, `pkg/gui/controllers/undo_controller.go` · MIT.
- **Cuidado:** não recupera arquivo nunca commitado; sempre mostrar o destino e confirmar.
- **Valor:** alto · **Esforço:** M

### 9. Conflito bloco a bloco
- **Situação:** escrito em 25/12/2026: o arquivo em conflito abre e mostra cada bloco com os dois lados e "Usar atual", "Usar recebida" ou "Usar as duas" (`app/src/local_git/conflict_blocks.rs` e `source_control/conflicts.rs`). Editar o resultado à mão continua no editor. Falta ver na tela.
- **Quem faz melhor:** SourceGit, `src/ViewModels/MergeConflictEditor.cs`; lazygit, `pkg/gui/controllers/helpers/conflict_origin_helper.go` · MIT.
- **Valor:** médio · **Esforço:** M a G

### 10. PR e resultado do CI ao lado do ramo
- **Situação:** parcial: consulta e cria PR pelo `gh` (`app/src/util/git.rs`); resultado do CI não encontrado.
- **Quem faz melhor:** lazygit, `pkg/commands/git_commands/github.go` · MIT.
- **Cuidado:** a conta do GitHub tem de seguir a pasta do projeto, nunca a conta ativa do `gh`. Por isso a primeira etapa é a pessoa escolher a conta de cada projeto; sem essa escolha, o Kikito não consulta nada.
- **Valor:** médio · **Esforço:** M

### 11. Botões das tarefas do projeto
- **O que é:** testes, lint e build do projeto como botões, com opção de repetir ao salvar.
- **Situação:** escrito em 25/12/2026; falta passar nos testes do GitHub e ver na tela. O painel "Tarefas" (`local_workspace/tasks/`) lista o que o projeto declara em `package.json`, `Cargo.toml`, `Makefile`, `justfile`, `Taskfile`, `composer.json` e `pyproject.toml` (`crates/kikito_environments/src/tasks.rs`), até duas pastas abaixo. Cada tarefa roda em um terminal do próprio painel, sem mudar de aba. "Repetir ao salvar" vem desligado, vale até fechar a janela, espera a execução anterior terminar e pausa se a tarefa mudar os arquivos que a fazem repetir. Nada roda antes de a pessoa confiar no arquivo, e o Kikito pergunta de novo quando os comandos mudam; scripts chamados por eles não entram nessa conferência.
- **Quem faz melhor:** go-task, `internal/editors/output.go` e `watch.go` · MIT.
- **Cuidado:** repetir ao salvar fica desligado por padrão e cancela a execução anterior, para não empilhar builds.
- **Valor:** médio · **Esforço:** M

### 12. Login OAuth2 e cookies na API
- **Situação:** feito. Código de autorização com PKCE, credenciais de cliente e renovação (`crates/kikito_api/src/oauth.rs`); cookies guardados por ambiente, com botão de limpar (`crates/kikito_api/src/cookies.rs`).
- **Quem faz melhor:** Yaak, `plugins/auth-oauth2/src/grants/authorizationCode.ts` e `crates/yaak-http/src/cookies.rs` · MIT.
- **Valor:** médio · **Esforço:** M

### 13. Avisos de agente com menos alarme falso
- **Situação:** feito, falta usar no dia a dia: avisa permissão, pergunta, fim e erro só depois de a parada se confirmar, cala quando o terminal está à vista, junta repetições por 60 s e o clique acha o painel mesmo se ele mudou de aba (`app/src/ai/agent_management/attention.rs`). O Claude local não precisa de plugin: o estado vem dos arquivos da sessão (`crates/kikito_conversation/src/watch.rs`).
- **Falta:** outros agentes sem plugin; o Windows ainda guarda cada aviso como um cartão separado.
- **Quem faz melhor:** zellij, `zellij-server/src/attention/tracker.rs` · MIT.
- **Valor:** médio · **Esforço:** M

### 14. WebSocket e GraphQL na API
- **Situação:** feito. GraphQL com variáveis e leitura do esquema (`crates/kikito_api/src/graphql.rs`); WebSocket com conectar, enviar e lista de mensagens (`crates/kikito_api/src/ws.rs`). Fica de fora: assinaturas GraphQL e envio de mensagem binária.
- **Valor:** depende dos projetos usarem · **Esforço:** M a G

## Já temos

Encadeamento de respostas, histórico e segredo mascarado na API (`crates/kikito_api`); espera de serviço pronto por porta, endereço, fim do comando ou saúde (`crates/kikito_environments/src/model.rs`); consumo por contêiner (`app/src/containers/docker.rs`); preparar bloco selecionado, rebase, stash e cherry-pick (`app/src/local_git/operations.rs`).

## Não fazer

- **Ramos simultâneos do GitButler:** mudam como o `git` comum enxerga o repositório, e a licença impede reaproveitar o código.
- **Ler a credencial do Claude Code para mostrar limites:** usa endereço interno, que pode mudar, e mexe em segredo de outro programa. A linha de status já entrega os limites.
- **Conduzir o Claude por SDK no modo conversa:** perde a mesma sessão no terminal, que é a base do nosso desenho.
- **Aviso no celular, por enquanto:** pede servidor de envio próprio; volta à lista se houver pedido.
