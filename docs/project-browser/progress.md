# Navegador por projeto — execução

## Operações duráveis validadas localmente — 01/12/2026

A integração seguinte, de eventos nativos, está em andamento. O observador do host e a
publicação e persistência de estado no coordenador foram implementados. Passaram 67 testes do
núcleo, três do observador, 22 do coordenador, smoke nativo composto e Clippy do host/aplicativo.
Os onze arquivos Rust e o smoke foram formatados por último, sem repetir verificações depois.
A validação da pane real continua pendente. Estado e evidências:
[native-events.md](native-events.md).

Seleção, navegação e fechamento agora têm planos de alteração no modelo e entradas no
coordenador Windows com confirmação de persistência. Os 62 testes do núcleo e seu Clippy
passaram, assim como os 16 testes do coordenador e Clippy do aplicativo. Os oito arquivos Rust
foram formatados por último, sem repetir testes/lint depois. Contrato, evidências e limites:
[durable-tab-operations.md](durable-tab-operations.md).

## Estado em 30/11/2026

Desenvolvimento iniciado. Objetivo completo: `impl/project-browser.md`. O primeiro incremento é o
host Windows/WebView2 na plataforma WarpUI; não é ainda o navegador de projetos do app instalado.

### Implementado

- Feature Cargo opcional `project-browser` em `warpui`, sem ativação padrão.
- `windowing/winit/browser.rs`: ambiente persistente compartilhado e páginas nativas anexadas à
  janela WarpUI, com navegação, limites em pixels lógicos, visibilidade, foco e DevTools.
- Objetos COM e callbacks ficam na thread STA. O ambiente usa `Rc`, impedindo envio entre threads.
  A página mantém o pai e o ambiente vivos e fecha seu controller no descarte.
- Objetos de host e WebMessage ficam desativados para o conteúdo remoto.
- Exemplo `project_browser`: duas páginas independentes em uma janela WarpUI. O perfil é persistente;
  CDP é desativado por padrão e só habilitado por argumento explícito para investigação.
- Smoke test Playwright com versão fixada, servidor local, perfil sintético próprio, fechamento
  normal da janela e reabertura com o mesmo perfil. Instruções em `script/project-browser/README.md`.

### Evidência já obtida

- `cargo check -p warpui --features project-browser -j 2`: passou.
- Build nativo do exemplo: passou. Runtime local WebView2: `158.0.4370.45`.
- Smoke final em `target/project-browser-evidence/run-5e9C2G/result.json`: quatro verificações passaram:
  compartilhamento de cookies/localStorage, navegação independente, persistência após restart e
  operação por Playwright/CDP no conteúdo embutido.
- Logs finais registraram browser PID 11964 no primeiro lançamento e 12520 no segundo. O probe
  verifica que todas as páginas apresentam o mesmo browser PID em cada lançamento.
- A primeira execução detectou o callback de encerramento ausente do exemplo; a correção permite
  liberar o runtime e reabrir normalmente o perfil.
- Corrida entre discovery HTTP e auto-attach Playwright foi tratada com espera pela sincronização
  dos targets/URLs, limitada por deadline. As asserções de páginas continuam obrigatórias.
- Mutação controlada de uma única expectativa, em cópia temporária do smoke: falhou com
  `ERR_ASSERTION`, exibindo a conta sintética real versus a expectativa intencionalmente errada.
  A cópia foi removida; `target/project-browser-negative.log` guarda o resultado.
- Scanner adicional da skill `e2e-reviewer` bloqueado no Git Bash/Windows: exige validação Unix de
  diretório temporário e `os.geteuid`. Esse scanner não foi declarado aprovado. Revisão manual e
  execução do smoke cobrem este incremento; `node --check` passou.

- `cargo clippy -p warpui --lib --example project_browser --features project-browser -j 2 -- -D warnings`:
  passou, inclusive depois do build e smoke finais. Logs em `target/project-browser-clippy-final.log`.
- Evidências sintéticas preservadas em `docs/project-browser/evidence/`.
- Verificação cloud não executada: `oz-dev` não está disponível e o candidato está somente local.
  Windows foi exercitado nesta máquina; outros sistemas e arquiteturas não foram verificados.
- A formatação é a última etapa do incremento, conforme AGENTS.md; não repetir testes/lint sem
  mudança posterior que invalide o candidato.

### Pendências do objetivo completo

1. Login Google/Facebook e OAuth de terceiros com ação humana; o smoke usa conta fictícia local e
   não comprova aprovação dos provedores para este motor.
2. Clipping/menus sobrepostos, DPI, foco, IME e leitor de tela em janela real. Screenshot da página
   por CDP não comprova composição do chrome do Kikito.
3. Ligar o modelo de grupos ao resolvedor real de projetos/terminais, persistir abas no SQLite e
   restaurar os controllers nativos sob demanda.
4. Pane do navegador, barra de endereço, comandos e Settings/Command Palette.
5. Gateway CDP autenticado, filtragem de targets/eventos, leases e tomada de controle pelo usuário.
6. Wrappers `kikito-play`, `kikito-browser exec` e MCP, herdando identidade do terminal.
7. Downloads/uploads, popups, permissões por site, histórico e recuperação de falhas.
8. Benchmark com as mesmas páginas do Opera e verificação adicional de plataforma quando aplicável.

Não substituir esses itens por vários browsers com perfis próprios: cookies devem permanecer
globais e a separação das abas precisa funcionar também para agentes no mesmo projeto.

### Continuidade

Não alterar os arquivos do trabalho de Git pré-existente para fazer este probe compilar. Ele está
intencionalmente no crate WarpUI, permitindo validação real do host sem depender dos matches de
GitDiff que bloquearam anteriormente a compilação do app. O executável instalado e `opera-play`
permanecem sem alterações desta implementação.

Depois dos gates de motor/composição, conectar o host ao modelo de projetos e construir o gateway.
Não marcar a feature completa a partir do resultado do smoke P0.

## Incremento: ownership e metadados

Implementado `crates/project_browser`, sem dependência de GUI ou de motor. O crate recebe o ID do
projeto existente e o UUID do terminal, mantém grupos distintos para navegação manual/agentes e
fornece enumeração de abas por sessão. Não depende do foco atual, nome de organização ou diretório
de cookies por projeto.

Uma aba aceita no máximo um lease de escrita. Desconexão, revogação de compartilhamento, fechamento
e tomada de controle humana invalidam o lease. A camada nativa/gateway ainda deverá drenar ou
cancelar comandos já enviados ao Chromium antes de permitir intervenção humana; o modelo apenas
rejeita comandos que apresentem leases revogados.

O snapshot versionado conserva IDs, ordem, seleção, URL, título, pin e zoom, sem guardar cookies,
targets CDP, grants ou leases. A restauração rejeita versões desconhecidas, identidades duplicadas,
seleção inválida, URLs não suportadas e zoom inválido. O snapshot ainda não substitui as migrations
e a escrita SQLite exigidas pela especificação.

O probe WarpUI agora associa cada página a um grupo do mesmo modelo e verifica essa associação
antes de posicioná-la. Os IDs de projeto do probe são sintéticos; isso não comprova o resolvedor do
workspace do aplicativo nem o isolamento de um endpoint CDP.

### Validação deste incremento

- `cargo test -p project_browser -j 2`: 19 testes passaram, incluindo quatro agentes em três projetos.
- Duas propriedades executam 64 casos cada, seed `20261130`: roundtrip JSON de metadados e sequências
  de aquisição/desconexão/tomada de controle. Testes não acessam navegador ou dados pessoais.
- Mutação em cópia do código em `target/project-browser-model-mutation`: ao remover a revogação
  em takeover, o teste detectou `Ok(())` onde deveria receber `Err(StaleLease)`.
- Teste de takeover do candidato final passou em `target/project-browser-model-takeover-final.log`.
- `cargo clippy -p project_browser --all-targets -j 2 -- -D warnings`: passou.
- Build do probe com o novo modelo: passou. Smoke nativo completo voltou a passar em
  `target/project-browser-evidence/run-hh8ORs/result.json`; log `target/project-browser-groups-smoke.log`.
- `cargo clippy -p warpui --lib --example project_browser --features project-browser -j 2 -- -D warnings`:
  passou no candidato com grupos; log `target/project-browser-groups-clippy.log`.
- Rustfmt aplicado ao crate do modelo e ao probe como última etapa deste incremento.

Próximo trabalho: persistência do modelo e integração ao control plane, preservando os gates de
autenticação/composição e a exigência do gateway CDP por agente. Ainda não há navegador integrado
ao pane de projeto nem atualização do executável instalado.

## SQLite: adaptador de metadados

Adicionados a migration `2026-11-30-000000_create_project_browser` e o módulo opcional
`persistence::project_browser`. Um snapshot versionado ocupa uma linha do banco existente;
a substituição é atômica e participa de transações do chamador. O coordenador global deverá
ser o único escritor. Terminais não devem gravar cópias independentes do snapshot.

A leitura valida o modelo e restaura grupos e abas sem leases ou grants. Dados corrompidos
retornam erro sem apagar o registro. Cookies e credenciais continuam no perfil do motor.
Detalhes e contrato: `crates/persistence/PROJECT_BROWSER.md`.

- Sete testes SQLite passaram: banco vazio, roundtrip e leases revogados, snapshot inválido,
  rollback transacional, corrupção, rollback da migration e reabertura de arquivo real.
- `cargo test -p persistence --features project-browser project_browser::tests -j2`: passou;
  log `target/project-browser-storage-tests.log`.
- `cargo clippy -p persistence --all-targets --features project-browser -j2 -- -D warnings`:
  passou; log `target/project-browser-storage-clippy.log`.
- Rustfmt aplicado aos arquivos Rust deste incremento depois dos checks.

A integração ao dispatcher do aplicativo, as gravações em eventos de navegação/fechamento
e a remoção conjunta com projetos ainda estão pendentes. Não há restauração SQLite no probe
nem no executável instalado. O navegador completo, o gateway CDP e a interface seguem em desenvolvimento.

## Integração da persistência ao aplicativo

A feature opcional `project-browser` do pacote `warp` agora conecta o adaptador SQLite à fila
existente de `ModelEvent`. A confirmação assíncrona é enviada depois da transação. A restauração
GUI carrega um `BrowserCoordinator` global; TUI e daemon não carregam esse estado. Erros de
leitura ficam preservados no coordenador, que não assume um conjunto vazio de abas nessa situação.
`persist_current` retorna uma future sem empréstimo do modelo, permitindo liberar o contexto GUI
antes de aguardar o SQLite.

Excluir projeto ou organização remove seus grupos na mesma transação do workspace. Uma gravação
atrasada com referência a um projeto removido é rejeitada. Essa operação não acessa o perfil do
motor nem seus cookies. Fechar os controladores nativos e atualizar o coordenador vivo após a
exclusão ainda estão pendentes.

Validação concluída até este checkpoint:

- Nove testes do adaptador passaram, incluindo remoção, rollback e rejeição de snapshot atrasado:
  `target/project-browser-workspace-storage-tests.log`.
- Clippy do pacote `persistence`, todos os targets e `-D warnings`: passou;
  `target/project-browser-workspace-storage-clippy.log`.
- `cargo check -p warp --lib --features project-browser -j2`: passou com a API final do coordenador;
  `target/project-browser-app-coordinator-check.log`. Dois avisos antigos de imports foram
  ajustados depois desse check; a execução dos testes abaixo inclui esses ajustes.
- Foram acrescentados os dois casos exaustivos `GitDiff` necessários para compilar o aplicativo.
  Escopo e justificativa separados em `docs/project-browser/git-build-compatibility.md`.

Em execução: `cargo test -p warp --lib --features project-browser
persistence::local_workspace_tests::browser_tests -j2`, com log em
`target/project-browser-app-workspace-tests.log`. Os dois testes exercitam exclusão de
projeto/organização com as migrations reais e rollback de uma exclusão inválida. Ainda não
há resultado: o build está compilando bibliotecas para a versão de teste do aplicativo.

Pendências deste candidato: terminar os testes do app, verificar o Clippy do app e aplicar
Rustfmt como última etapa. Os arquivos deste incremento ainda não receberam a formatação final.
As operações de navegação do coordenador, resolvedor de identidade, host no pane, gateway CDP,
CLI/MCP e gates nativos de login/composição continuam pendentes. O executável instalado não mudou.

## Ordenação da fila e preparação da prova de composição

Revisão encontrou uma falha na API de gravação: o snapshot só entrava na fila quando a future
era polled. A API e `BrowserCoordinator::persist_current` agora enfileiram imediatamente; a
future sem empréstimo da GUI aguarda somente a confirmação. Isso preserva a ordem de solicitação
mesmo quando clientes aguardam as respostas em outra ordem.

Quatro testes foram acrescentados em `app/src/browser_tests.rs`: ordem inversa de espera,
fila cheia sem substituir o primeiro snapshot, restore corrompido sem gravar estado vazio e
writer encerrado sem confirmação falsa. Ainda não foram executados. O build já ativo dos testes
de workspace continua compilando o crate principal e inclui o módulo novo; depois será necessário
executar também o filtro `browser::tests` no binário de testes resultante.

O probe recebeu `--overlay-probe`, que desenha uma faixa magenta atravessando cabeçalho e página.
`script/project-browser/composition.mjs` prepara uma página sintética verde e captura a janela
real pelo helper `capture-host.ps1`. Controles independentes verificam que tanto a faixa no
cabeçalho quanto a página fora da faixa estão visíveis antes de classificar a sobreposição.
Falhas de captura são inconclusivas, não uma falha atribuída ao motor. A prova ainda não rodou;
o build do probe está aguardando a execução dos testes liberar o diretório de build.

Sintaxe JavaScript e parsing PowerShell foram verificados durante a preparação; a execução real
e a inspeção da imagem continuam obrigatórias. Contexto, fontes Microsoft e limites da prova:
`docs/project-browser/composition-gate.md`. O resultado visual, mesmo positivo, não aprova os
gates de entrada, DPI alternativo, IME ou acessibilidade.

Processos em andamento e logs: testes do app em `target/project-browser-app-workspace-tests.log`;
build do probe em `target/project-browser-overlay-build.log`. Não reiniciar por ausência de output.
Clippy e formatadores finais deste novo candidato ainda estão pendentes.

## Operações de metadados e transferência de abas

O modelo agora recebe commits de URL/título, seleção de aba própria, reordenação completa,
pin e zoom. Entradas inválidas não modificam o snapshot. Uma seleção persistida não pode
apontar para uma aba de outro grupo, mesmo quando ela foi compartilhada para automação.

`move_tab_as_user` transfere ownership para um grupo existente, ajusta a seleção de origem,
preserva a seleção de destino quando presente e revoga lease e compartilhamentos anteriores.
Uma pausa de controle humano continua ativa no novo grupo. Mover para o mesmo grupo é idempotente.
O host/gateway ainda deve drenar comandos emitidos antes de efetivar uma transferência de controle.

Verificação isolada com o `rustc` do ambiente, compilando o arquivo real `src/lib.rs` com seu módulo
real de testes e os rlibs exatos registrados anteriormente pelo Cargo: **27 testes passaram**,
incluindo três propriedades com 64 casos cada (192 casos gerados, seed `20261130`). Não é um stub
do modelo nem uma validação do aplicativo ou do navegador nativo. Log:
`target/project-browser-tab-verification-tests.log`; dependências usadas:
`target/project-browser-tab-verification-dependencies.json`.

Duas mutações em cópias sob `target/project-browser-move-mutation-*` foram rejeitadas pelo teste
de transferência. Sem limpar o lease, o novo proprietário ficou impedido de adquirir a página;
sem limpar compartilhamentos, o agente antigo conseguiu adquirir uma página transferida para
outro projeto. O código real não recebeu essas mutações. Logs `lease/test.log` e `sharing/test.log`
nos respectivos diretórios; ambos têm falha de asserção esperada, com saída 101.

A execução Cargo desses 27 testes foi enfileirada com log
`target/project-browser-tab-operations-tests.log`. Continua aguardando o build do app, assim como
o build do probe. O processo do compilador do app foi conferido ativo, com CPU acumulada crescente.
Essas esperas foram resolvidas no checkpoint abaixo; a funcionalidade completa continua pendente.

## Checkpoint validado: composição e integração de persistência

Os 27 testes do modelo passaram pelo Cargo, incluindo 192 casos gerados. Os nove testes SQLite,
os dois testes do app com migrações reais e os quatro testes de fila também passaram. O build frio
do harness do app levou 29 minutos; o atraso não era uma falha dos testes.

O protótipo DirectComposition coloca a superfície wgpu acima das páginas WebView2. A captura física
`run-u21A7c` confirmou o overlay magenta sobre a página verde em 1280×800, escala 1. Os smokes dos
hosts composto (`run-zG5FUp`) e HWND (`run-zstt4Q`) passaram para armazenamento compartilhado,
navegação independente, reinício com perfil persistente e Playwright/CDP. Evidências promovidas
estão em `docs/project-browser/evidence/`. Isso não comprova OAuth real ou entrada física.

Passaram os dois testes de arredondamento dos limites físicos e os testes de regressão de links
externos e URLs vazias. Clippy com `-D warnings` passou para modelo, persistência, app com testes
e host nativo com testes/probe. A última guarda desativa entrada ao iniciar a ocultação de uma
página, mesmo se a chamada nativa falhar; esse caminho de falha ainda não tem injeção de teste.

Logs finais: `target/project-browser-app-clippy-final.log`,
`target/project-browser-composed-input-guard-clippy.log`,
`target/kikito-external-link-regression.log` e `target/kikito-empty-url-regression.log`.
Os ajustes mínimos de compatibilidade do código Git preexistente estão documentados em
`git-build-compatibility.md`.

Próxima etapa: encaminhar entrada real pelo viewport e provar clique em overlay sem atravessar
para a página, foco, ocultação, clipping e resize. Permanecem pendentes a área transparente no
pane real, IME/acessibilidade, DPI alternativo, OAuth Google/Facebook, runtime por identidade de
projeto/terminal, gateway CDP com escopo e drenagem de comandos, CLI/MCP e interface completa.
O aplicativo instalado não foi substituído. Este checkpoint não conclui a feature nem aprova
definitivamente o motor.

## Entrada física: cliques entre páginas e sobreposição

O probe composto recebeu uma ponte de botão esquerdo com foco da página no pressionamento,
conversão de posição por página e retenção da identidade pressionada até o release. O estado
do botão WarpUI do overlay é persistente no `ProbeView`. O release da página é encaminhado
mesmo quando um filho consome o evento; ainda falta captura além dos limites da janela.

O teste `composition.mjs --composed --input` passou no binário real. Win32 `SendInput` gerou
os cliques; Playwright apenas observou os contadores. Na janela 1280×800, escala 1, a primeira
página recebeu (400,236) e (420,256); a segunda recebeu (260,236) e (280,256). Um clique no
overlay chegou uma vez ao WarpUI sem chegar a nenhuma página, e o cabeçalho não gerou clique
nas páginas. A captura física foi inspecionada. Resultado `run-8iuIEJ`, log
`target/project-browser-physical-two-page-click.log`, cópias sem perfil em `evidence/`.

O build do probe e Clippy de `warpui` com lib, testes e exemplo passaram. Esta prova cobre
cliques simples, não teclado/IME, drag completo, wheel, modificadores, acessibilidade ou DPI
alternativo. A próxima integração deve tratar essas rotas e o retorno de foco para o terminal.

## Teclado físico e retorno de foco ao host

`BrowserPage::focus_parent` devolve o foco ao HWND proprietário e confirma o resultado com
`GetFocus`. O probe chama essa operação ao pressionar o cabeçalho ou o overlay. A digitação
continua nativa no WebView2; não há injeção de texto por JavaScript ou CDP.

`composition.mjs --composed --input` passou em `run-tGQrcZ`: texto independente nas duas páginas,
retorno ao host pelo cabeçalho e pelo overlay sem receber keydown nas páginas, retomada da
primeira página, texto Unicode com acentos, edição por Backspace, Tab entre controles e
ativação de botão com Enter. O helper `type-host.ps1` usa SendInput, verifica a janela em
primeiro plano e não altera o foco. Ele diferencia texto Unicode de teclas virtuais; a
instrumentação inicial observava somente KeyDown do WarpUI e não servia para comprovar a
recepção de VK_PACKET/TypedCharacters. Esses timeouts iniciais não são uma prova conclusiva
da falha de foco. A execução final usa H/O virtuais para observar o host e asserções DOM
independentes para verificar ausência de entrada nas páginas.

Build e Clippy do host, testes e exemplo passaram. Logs:
`target/project-browser-keyboard-focus-build.log`,
`target/project-browser-keyboard-navigation-test.log`,
`target/project-browser-keyboard-focus-clippy.log`. Evidências sem perfil em
`evidence/composed-keyboard-result.json` e `evidence/composed-keyboard.png`.

Isso ainda não comprova IME, atalhos, traversal para fora da página, foco na ocultação,
wheel, arrasto completo ou leitor de tela. O pane de produção e a coordenação de runtime
por projeto/terminal continuam pendentes.

## Ponte reutilizável de hover/roda e reprodução de reentrada

Foi adicionado `BrowserInputSurface`, com hit test/clipping/z-index do WarpUI, roda por linhas
com frações persistentes e tradução da direção horizontal do winit Windows. O ambiente agora
coordena o dono do ponteiro por referência fraca, para enviar saída antes de entrada e ignorar
uma saída atrasada de outro elemento. A inicialização invalida a view depois de criar páginas;
bounds físicos iguais são preservados sem repetir SetBounds; bounds do controller composto
agora mantêm a posição na janela como no exemplo oficial da Microsoft.

O candidato passou em 11 testes filtrados de `warpui` e em Clippy de lib/testes/exemplo.
**O teste físico completo não passou**: `run-weV3Jn` reproduziu perda de hover na volta a uma
coordenada anterior. A causa ainda está sob investigação. Logs, sequência e limites da prova
estão em [input-gate.md](input-gate.md). Resultados positivos de execuções anteriores não
aprovam esse candidato. O gate de entrada continua aberto e a implementação completa continua
pendente. Não há atualização do aplicativo instalado.

## Vínculo de target nativo e isolamento do diagnóstico

O host agora consulta a identidade CDP pelo controller e rejeita respostas inválidas, sem
inferência por URL. Os smokes composto e HWND passaram com resolução por target ID, incluindo
duas páginas na mesma URL e preservação do vínculo na navegação exercitada. O teste sem porta
também passou: dois IDs de `about:blank`, nenhum listener TCP do browser no ponto verificado
e encerramento normal. Detalhes e evidências em [target-identity.md](target-identity.md).

Passaram 13 testes filtrados de `warpui` e Clippy de lib/testes/exemplo. Isso ainda não liga
o runtime aos projetos reais nem implementa o gateway. A comparação de entrada sem emulação
de foco e sem Playwright reproduziu a falha; não há atribuição conclusiva ao motor. O harness
agora tem diagnóstico só de ponteiro e resultados com fase/modo, sem declarar o teste completo
aprovado. As tentativas físicas mais recentes foram impedidas pela guarda de foreground.
O aplicativo instalado continua inalterado; a feature completa e o gate de entrada permanecem
pendentes.

## Reserva e geração de runtime no modelo central — 01/12/2026

O modelo agora reserva criações assíncronas e vincula targets reais a uma geração da aba.
Conclusões antigas são rejeitadas após cancelamento, transferência, fechamento ou remoção de
projeto. Recriar um controller com o mesmo target ID não revalida lease, comando em fila ou
evento antigo. Vínculos não são persistidos. O probe usa a reserva antes de criar o controller,
registra seu target depois e limpa uma reserva que falhou sem segurar RefCell durante o await.

Passaram 37 testes do modelo, nove SQLite, os smokes composto/HWND e a prova sem porta.
Clippy de modelo/persistência e do host/testes/exemplo também passou. Detalhes, evidências e
limites: [runtime-bindings.md](runtime-bindings.md). A drenagem de I/O já emitido e a integração
com o coordenador real continuam pendentes. O gate de entrada permanece aberto; nenhuma
atualização do aplicativo instalado foi feita.

## Drenagem de comandos em andamento — 01/12/2026

O modelo agora rastreia operações emitidas por token e geração, inclusive após revogação,
transferência, fechamento ou exclusão. Takeover humano e novos leases/runtimes aguardam
a drenagem; confirmações repetidas ou antigas não liberam outra operação. O probe exercita
esse caminho com uma consulta assíncrona real ao WebView2 antes da prontidão.

Passaram 46 testes do modelo, nove SQLite, os smokes composto/HWND e a prova sem porta.
Clippy passou e duas mutações que liberavam a barreira cedo foram detectadas por asserções.
Detalhes e limites: [command-drain.md](command-drain.md). Falta ligar essa barreira ao
coordenador, ao transporte e à entrada física reais, incluindo crash/cancelamento sem callback.
O gate de reentrada do ponteiro permanece aberto e o aplicativo instalado continua inalterado.

## Host nativo e pesquisa de reaproveitamento — 01/12/2026

O coordenador Windows agora observa os projetos reais e possui uma API interna de criação
oculta, conclusão revalidada e retirada de controllers após a drenagem. O runtime mantém
um ambiente/perfil compartilhado e o probe usa esse mesmo adaptador. Passaram 46 testes do
modelo, seis do coordenador e Clippy de aplicativo, modelo e host/testes/exemplo.

O smoke composto e a prova sem porta passaram. O HWND passou na repetição, mas a tentativa
anterior perdeu localStorage após reinício; a intermitência continua aberta. Detalhes e
evidências em [native-lifecycle.md](native-lifecycle.md). Isso não entrega a pane completa,
o gateway nem a aprovação dos gates de entrada, shutdown e OAuth.

A pesquisa solicitada pelo usuário comparou nove candidatos de navegador, UI e embedding.
Referências, limitações e proposta de distribuição visual por projeto estão em
[github-reuse-research.md](github-reuse-research.md). Nenhuma dependência externa nova foi
adotada por essa pesquisa. O aplicativo instalado continua inalterado.

## Reaproveitamento autorizado e encerramento nativo — 01/12/2026

Após autorização explícita, o RustChrome foi clonado na revisão auditada. O primeiro componente
adaptado é o resolvedor de endereço/busca, com atribuição MIT e mudanças para localhost e política
de navegação do Kikito. Passaram 49 testes do modelo e Clippy. A barra visual ainda precisa
consumir esse módulo. Detalhes em [rustchrome-reuse.md](rustchrome-reuse.md).

O host agora fornece observação de `BrowserProcessExited`, usada no fechamento do probe enquanto
o loop da GUI permanece ativo. Smoke de janela e composição, prova sem porta e 13 testes do host
passaram, além de Clippy. O smoke exige confirmação nativa de liberação antes da saída do host.
Evidências e limites em [runtime-exit-verification.md](runtime-exit-verification.md).
Isso ainda não liga o encerramento ao aplicativo completo nem resolve os gates pendentes de foco,
OAuth, gateway e pane. A perda intermitente anterior de localStorage segue sem causa confirmada.

## Criação durável de abas — implementação em validação

O modelo agora prepara uma aba sem publicá-la e permite confirmar sua publicação sem substituir
controladores, concessões ou comandos existentes. O coordenador Windows liga essa operação à
confirmação da fila SQLite, revalida o projeto e expõe um resultado assíncrono sem manter borrow
da GUI. Detalhes: [durable-tab-creation.md](durable-tab-creation.md).

O `cargo check -p warp --lib --features project-browser -j2` passou. A suíte final do modelo passou
com 56 testes, incluindo a separação por projeto/terminal, e Clippy de todos os seus alvos passou.
O controle negativo que removeu a proteção contra metadados alterados falhou nos dois cenários
esperados, numa cópia isolada. Os testes do aplicativo ainda estavam compilando no último checkpoint,
em `target/project-browser-creation-app-tests.log`. Portanto, esta revisão ainda não está validada
por completo nem formatada; faltam os resultados finais, Clippy e a formatação ao encerrar a edição.
A operação ainda não está ligada à pane visual.

Na revisão, a comparação global do snapshot foi restringida à sessão de destino: excluir outro
projeto enquanto a gravação aguarda confirmação não deve rejeitar uma criação válida. O novo
teste falhou na versão anterior numa cópia isolada e passou no modelo corrigido. A execução de
testes do aplicativo já em andamento começou antes desse ajuste e ainda precisa ser seguida pela
validação da revisão final, incluindo o novo caso de coordenador.

## Diagnóstico de entrada durante a compilação final

A tentativa física `run-Mc4nhi` foi interrompida pela guarda de primeiro plano antes de enviar
roda. O harness foi ajustado para distinguir essa indisponibilidade de uma asserção funcional:
o resultado é inconclusivo com motivo explícito, preservando exit code de falha. Cinco testes
Node passaram; o controle negativo falhou nos dois casos esperados. Não houve aprovação do gate
de reentrada. A varredura E2E ficou incompleta por infraestrutura do scanner no Windows.
Evidências e limites: [input-gate.md](input-gate.md). Os testes finais do aplicativo continuam
na execução já iniciada, sem reinício.

O mapa de integração da interface está em [pane-integration.md](pane-integration.md), com locais
concretos de panes, restauração, editor de endereço, geometria e composição. Ele não representa
uma pane já implementada. A classificação de diagnóstico passou a incluir também a recusa de
primeiro plano do teclado; a suíte atual tem seis testes Node aprovados.

## Criação durável — validação local concluída

A revisão final passou nos 56 testes do modelo e nos dez testes do coordenador, incluindo a
remoção de outro projeto durante a gravação. Clippy de todos os alvos do modelo e de biblioteca
e testes do aplicativo passou com `-D warnings`. A formatação dos seis arquivos Rust foi feita
por último, sem repetir testes/lint depois. O contrato e as evidências estão em
[durable-tab-creation.md](durable-tab-creation.md).

Isso conclui esta operação interna de criação, não o navegador completo. Permanecem pendentes
a pane, operações duráveis de navegação/fechamento/seleção, eventos nativos, gateway/CLI/MCP,
Settings e os gates de entrada, OAuth, DPI e acessibilidade. O aplicativo instalado e o Opera
continuam inalterados. Verificação cloud não foi executada: `oz-dev` não está disponível neste
ambiente e esta revisão segue apenas no checkout local.

## Abertura da região nativa sobre fundo opaco

A cena WarpUI e o renderer WGPU agora permitem limpar apenas a região destinada ao conteúdo
nativo, preservando clip e ordem de camadas. O probe composto passou a usar fundo inteiramente
opaco; a captura real confirmou a página visível e o overlay acima dela. Passaram seis testes
de cena, dois de scissor, treze existentes de browser/host/input, build do exemplo e Clippy.
O smoke composto também passou. A formatação foi executada por último.

Evidências e limitações: [native-surface.md](native-surface.md). Isso prepara a integração visual,
mas não entrega a pane. Ainda é necessário sincronizar o clip do visual nativo com o clip herdado,
especialmente com fundos semitransparentes, além das operações de navegação/fechamento no coordenador.

## Geometria e clip herdado no visual nativo

O host e `BrowserInputSurface` agora aplicam a geometria do layout e o clip herdado também ao
visual DirectComposition. A prova com UI semitransparente passou com viewport DOM preservado,
conteúdo verde dentro do clip e azul de fundo fora dele. Ela expôs e permitiu corrigir a ordem
de inserção de páginas sobrepostas. Passaram 16 testes de host/browser, build do exemplo,
Clippy e smoke composto. A formatação foi executada por último.

Detalhes, artefatos e limites em [native-viewport.md](native-viewport.md). A pane real e as
operações de navegação/fechamento no coordenador continuam pendentes; os gates de entrada,
OAuth, DPI, acessibilidade e intermitência de armazenamento permanecem abertos.

## Pane do navegador — primeira fatia da interface (01/12/2026)

Referência visual: canvas "Kikito Terminal — Design System + Navegador" e `impl/project-browser-ui-plan.md`.
Medidas extraídas dos artboards em `docs/project-browser/ui-spec/`.

Implementado atrás de `windows` + `local_fs` + `project-browser`:

- `app/src/browser/view.rs`: `BrowserView`. O cabeçalho da pane é o chrome do navegador: grupos (30 px),
  abas (34 px, aba de 26 px), endereço (40 px, omnibox de 28 px), banner de controle e de erro (32 px).
  O corpo é a página nativa via `BrowserInputSurface`, ou o estado vazio.
- `app/src/pane_group/pane/browser_pane.rs`: `BrowserPane`; `IPaneType::Browser` e `LeafContents::Browser`.
  A pane não é restaurada no restart; as abas continuam no snapshot do coordenador.
- `WorkspaceAction::OpenLocalBrowser` e botão "Navegador" na barra de abas do projeto.
- `project_browser::BrowserModel`: `sessions_for_project`, `is_human_controlled`, `has_agent_lease`.

Validação deste candidato:

- `cargo check -p warp --lib --features project-browser,local_fs -j2`: passou. Atenção: sem `local_fs` o módulo
  `browser` não é compilado; um check só com `project-browser` não valida esta interface.
- Controle negativo: `compile_error!` temporário em `view.rs` foi apontado pelo compilador e removido.
- `cargo test -p project_browser -j2`: 72 testes passaram, cinco novos dos acessores.
- `cargo clippy -p warp --lib --features project-browser,local_fs -j2 -- -D warnings`: passou após corrigir
  um `needless_borrows_for_generic_args`.
- Rustfmt aplicado por último somente a `view.rs`, `browser_pane.rs` e ao crate `project_browser`.

Ainda sem prova: execução no app real, comparação visual com o artboard 04, ocultação da página nativa ao trocar
de aba do workspace, foco/atalhos (Ctrl+L/T/W), menu, histórico, downloads, Settings e ferramentas de dev.

## Pane do navegador — correções achadas por leitura e ponte de entrada (01/12/2026, noite)

Defeitos que compilavam e foram corrigidos antes da primeira execução:

- O framework corta `HeaderContent::Custom` em `PANE_HEADER_HEIGHT` (34 px,
  `app/src/pane_group/pane/view/header/mod.rs`). O chrome do navegador (104 px ou mais) passou para o corpo da
  `BrowserView`; `should_render_header` devolve `false`. Em split, este pane não é arrastável pelo cabeçalho.
- `BrowserInputSurface` só encaminhava hover e roda. Novo `with_button_input`: clique, duplo clique e arraste
  do botão esquerdo, foco de teclado na página ao pressionar e devolução ao host ao pressionar fora, ao
  ocultar e ao fechar a página. Com lease de agente sem controle humano, a view não habilita botões.
- Abas restauradas não tinham controlador e ninguém o pedia. A view cria a página sob demanda, uma tentativa
  por aba, com retângulo provisório quando o layout ainda não existe (a superfície reposiciona no paint).
- Navegar como usuário sempre marca controle humano; o banner "Devolver ao agente" ficou restrito a grupos
  de terminal.
- O id de posição da área da página é único por view.
- Menu "⋯" (`view_menu.rs`): Nova aba, Ferramentas do desenvolvedor e Abrir no navegador externo ligados;
  demais itens desabilitados por falta de backend.

Validação: `cargo test -p warpui --features project-browser -j2 browser` (20 testes, um novo),
Clippy de `warpui` (lib, testes, exemplo) e de `warp` (lib, `project-browser,local_fs`) com `-D warnings`
passaram no candidato final. Rustfmt por último nos arquivos novos e em `browser_input.rs`.

Sem prova ainda: execução no app, comparação com o artboard 04, clique/teclado reais na pane, atalhos com a
página em foco, popups, botão direito e cursor (ver `pane-input-gaps.md` quando concluído).

Acesso dos agentes: `agent-access-plan.md`. Bloqueio verificado: o control plane local não publica no Windows
(`local_control_publication_supported`), então `warpctrl` não alcança o navegador hoje.

### Revisões independentes (duas rodadas) e correções

Uma revisão por leitura apontou seis defeitos altos e dez médios; uma segunda conferiu as correções e achou
regressões. Corrigido no código:

- Nova aba passa pela fila de ações e é selecionada; o endereço digitado vira o texto exibido, então redirects
  seguintes sincronizam a omnibox.
- Página presa em "Iniciando": a view consulta `is_native_page_pending`, `pending_tab` e o erro nativo; Recarregar
  força nova criação. O erro de criação é guardado por aba.
- Um apresentador por projeto: `BrowserPane::pre_attach` recusa um segundo pane anexado (undo-close, reanexação de
  aba); panes ocultos para undo não ficam marcados como anexados; `release_pages` e `hide_pages` não tocam páginas
  que outro pane ainda apresenta. O botão "Navegador" foca o pane existente.
- Controle: `take_tab_control` no coordenador (sem a trava de persistência, para pausar um agente durante a
  navegação dele); sem `with_button_input` a superfície não encaminha hover, roda nem arraste e devolve o teclado.
- `set_visible(false)` oculta antes de devolver o foco; voltar/avançar seguem `native_navigation_state`.

Pendente e registrado: página presa à janela que a criou (arrastar aba entre janelas ou fechar a janela dona);
nenhum chamador de `acquire`/`grant_access` existe ainda no app, então as regras de lease foram verificadas contra o
modelo e não contra um agente real; mensagens de erro do coordenador ainda em inglês.

## Zoom do app e troca de abas — validado no app real (02/12/2026)

Defeito relatado pelo usuário: Ctrl + "+" quebrava a página (o "buraco" do WarpUI crescia com o zoom, a página
nativa não) e a página continuava por cima ao trocar de aba do workspace.

- A cena usa DPI × zoom do app (`warpui_core/src/presenter.rs:347`); a página usava só o DPI. `BrowserPage` agora
  guarda a escala da cena que a pintou (`set_layout_scale`, chamada no paint de `BrowserInputSurface`) e a usa no
  viewport e nas coordenadas de mouse.
- A página nativa fica fora da árvore do WarpUI, e trocar de aba não desanexa o pane. `BrowserComposition` marca as
  visuais pintadas em cada quadro; `Window::render_scene` chama `finish_frame`, que retira da árvore as que não foram
  pintadas. Elas voltam no próximo paint.
- Abas cujo título é só o host mostram host, porta e caminho.

Validação: testes do host, Clippy de `warpui` e `warp` com `-D warnings`, build do `warp-oss`. No app (perfil
`parity`): abrir com zoom salvo, reduzir o zoom, Ctrl+Shift+T, voltar ao navegador, ampliar e trocar de novo.
Capturas em `evidence/ui/` (`z-zoomed-open.png`, `z-out.png`, `t-terminal.png`, `tabs-zoom-sequence.png`,
`t-terminal-2.png`).
