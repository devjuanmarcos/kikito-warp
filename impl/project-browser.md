# Navegador do Kikito: perfil global, abas por projeto e automação por terminal

## Objective

Oferecer navegação dentro do Kikito Terminal, com várias abas por projeto e acesso automático por
agentes executados nos terminais. Cookies, sessões autenticadas, armazenamento de sites e histórico
persistem globalmente no perfil local do Kikito, independentemente de projeto ou organização.
Abas e controle de automação têm identidade própria para impedir que agentes disputem a mesma página.

Status: desenvolvimento iniciado em 30/11/2026. O host Windows WebView2 e seu probe WarpUI estão
implementados atrás da feature Cargo `project-browser`. A funcionalidade completa ainda não está
integrada ao aplicativo. Evidências e pendências: `docs/project-browser/progress.md`.
A escolha definitiva do motor continua dependendo das provas técnicas descritas abaixo.

## Business context

O fluxo atual usa `opera-play`, cujo wrapper local é
`D:/DEVJUANMARCOS/TOOLS/playwright-opera-gx.ps1`. Ele conecta `@playwright/cli` ao Opera GX na porta
9223 por padrão e usa uma sessão `opera-gx-main-v5-<porta>`. O launcher usa o perfil persistente real
do Opera. Isso preserva logins, mas vários terminais acabam usando o mesmo navegador e a mesma
seleção de abas. Uma nova porta ou um novo nome de sessão do CLI, isoladamente, não cria propriedade
das páginas.

O usuário deseja substituir esse fluxo por uma experiência integrada ao projeto, mantendo login
único local e operação autônoma por Codex, Claude ou outros agentes capazes de executar comandos
ou usar MCP/CDP. Entender “Cloud” no pedido como possível referência ao Claude; agentes realmente
remotos também são considerados, com transporte explícito, sem presumir acesso à máquina local.

## Repository context relevant to the feature

Fatos verificados no checkout:

- Aplicação Rust com GUI WarpUI/winit; o host WebView2 inicial agora existe em
  `crates/warpui/src/windowing/winit/browser.rs`, atrás de feature Cargo opcional.
- `crates/project_browser` contém o modelo de grupos, abas e leases e o snapshot de metadados.
  A feature opcional `project-browser` do app conecta a restauração GUI e a fila SQLite ao adaptador
  de metadados. O coordenador Windows já oferece operações com confirmação de persistência e
  recebe eventos de navegação nativa. A resolução confiável de terminais e a pane real ainda
  precisam ser integradas; evidências e limites estão em `docs/project-browser/native-events.md`.
- `app/src/local_workspace/model.rs` contém `OrganizationId`, `ProjectId`, `LocalProject` e
  `WorkspaceModel`, incluindo associação entre projeto e abas do terminal.
- `app/src/persistence/local_workspace.rs`, `app/src/persistence/sqlite.rs` e
  `crates/persistence/src/schema.rs` sustentam o workspace local via Diesel/SQLite.
- `app/src/pane_group/pane/mod.rs` centraliza tipos e handles de panes. Adicionar um navegador exige
  atualizar matches exaustivos, restauração, foco e representação das abas.
- `crates/warp_terminal/src/focus_env.rs` já injeta `WARP_TERMINAL_SESSION_UUID` e `WARP_FOCUS_URL`.
  O UUID pode identificar o terminal de origem; não confundir esse valor com o ID opaco de pane do CLI.
- `crates/local_control` oferece discovery, seleção de instância, envelopes, catálogo de ações e
  credenciais. `app/src/local_control` faz o despacho na thread da GUI. A autenticação existente
  concede uma ação exata; uma conexão CDP duradoura precisa de um contrato de lease adicional.
- `crates/warp_cli/src/local_control` implementa `warpctrl`, inclusive modo embutido no executável.
- `app/src/settings/local_control.rs` e Settings > Scripting controlam a automação local. Não ignorar
  essa configuração ao criar o navegador.
- `crates/warpui/src/windowing/winit/windows/window_ext.rs` já acessa HWND de janelas winit.
  Isso é ponto de integração, não comprovação de composição com WebView2.
- `crates/warpui/src/browser.rs` contém utilidades para a aplicação executada no browser/WASM;
  esse nome não significa que já exista um navegador de sites embutido.

### Reuse candidates

Reutilizar workspace local para identidade de projeto; persistência existente para metadados;
local control para descoberta e comandos; UUID do terminal para contexto herdado; WarpUI para
barra de endereço, abas e ações; diálogos e seletores nativos existentes quando adequados.
Não criar um segundo cadastro de organizações/projetos nem um servidor de controle independente
sem integrar discovery e revogação existentes.

### Pesquisa de fluxos e motores

| Referência | O que aproveitar | Limite relevante |
| --- | --- | --- |
| VS Code Integrated Browser | Abas no editor, histórico, permissões por site, inspeção e contexto para agentes | Distinguir armazenamento global de armazenamento por workspace; não copiar o modo efêmero como padrão do Kikito |
| VS Code Browser Tools | Ciclo editar, abrir app, interagir, observar console/screenshot e corrigir | O isolamento de agentes documentado usa sessões efêmeras; aqui o requisito de login global precisa de outro arranjo |
| Playwright CDP/WebView2 | Conectar à página real apresentada ao usuário | CDP tem fidelidade inferior ao protocolo próprio do Playwright; suporte precisa ser medido por recurso |
| Playwright MCP | Integração neutra entre LLMs por ferramentas e endpoint existente | Não compartilhar indiscriminadamente o mesmo contexto MCP entre agentes |
| browser-use | Conexão a navegador existente por `cdp_url` | Compatibilidade do cliente e autenticação do transporte exigem teste com versão fixada |
| WebView2 | Candidato Windows: runtime Chromium do sistema, UDF persistente e controles nativos | Login Google, criação de páginas via CDP e integração visual são gates, não promessas |
| CEF com bootstrap Chrome atual | Candidato com Chromium distribuído pela aplicação e presença em vários sistemas | Empacotamento, atualizações, sandbox e integração são responsabilidade maior; não garante OAuth Google |
| Wry | Abstração Rust para webviews nativas | Motores mudam por sistema; WebKit fora do Windows não garante CDP Chromium uniforme |
| Obscura instalado | Motor headless auxiliar para extração | `fetch --help` e `serve --help` não oferecem attach a um CDP externo; não declarar compatibilidade de cliente inexistente |

Recomendação inicial: fazer a prova Windows com WebView2 diretamente no host WarpUI. Avaliar CEF
se os gates falharem ou se CDP Chromium uniforme em outros sistemas se tornar requisito imediato.
Não reescrever o terminal em Electron/Tauri para obter essa funcionalidade. Não iniciar a UI completa
antes de validar autenticação e automação. Leveza deve ser medida com as mesmas páginas do Opera,
não inferida apenas do tamanho do instalador ou de benchmarks de um motor headless.

## Scope

- Navegador embutido com barra de endereço, voltar/avançar, recarregar/parar, busca, zoom, abas,
  popups, uploads, downloads e ferramentas de desenvolvedor.
- Perfil global local do Kikito; grupos de abas por projeto; grupos de agente dentro do projeto.
- Restauração de abas e histórico global; páginas abertas sob demanda e gestão de memória.
- CLI com contexto automático do terminal, CDP com escopo e integração MCP/Playwright.
- Settings > Navegador para armazenamento, histórico, integração com agentes e diagnóstico.
- Tratamento de autenticação, falhas de renderização, reconexão e concorrência como parte da entrega.

## Out of scope

Sincronizar cookies entre computadores, importar silenciosamente o perfil Opera, implementar
gerenciador de senhas/sync de conta do Chrome, catálogo de extensões, ou trocar o navegador padrão
do Windows. Esses itens não são pré-requisitos para persistir sessões autenticadas de sites.
Obscura como cliente do navegador embutido depende de suporte adicional comprovado.

## Business rules

1. Há um perfil persistente global por usuário/instalação local do Kikito. Projetos e organizações
   compartilham esse perfil; não recebem diretórios de cookies separados.
2. Compartilhamento preserva isolamento normal por origem do navegador. Não tornar cookies ou
   localStorage de um domínio acessíveis a páginas de outro domínio.
3. `sessionStorage`, DOM, formulários não enviados e estado JavaScript não são sincronizados
   artificialmente. Continuam sujeitos às regras da plataforma web e da página.
4. Fazer logout, trocar a conta ativa de um site, apagar cookies ou alterar armazenamento de uma
   origem pode afetar todos os projetos. Abas separadas não tornam contas independentes.
5. As abas pertencem ao projeto por ID estável. Mover um projeto entre organizações preserva suas
   abas. Excluir um projeto remove seus metadados de abas, sem apagar cookies/histórico global.
6. Proposta padrão: cada terminal/agente possui um grupo de abas dentro do projeto. Dois agentes no
   mesmo projeto não recebem a mesma aba por acaso. Compartilhar uma aba é uma ação explícita.
7. Uma aba tem no máximo um lease de escrita de agente. O usuário pode assumir controle, pausando
   o agente; leitura simultânea não autoriza navegação, clique ou fechamento.
8. Trocar foco de janela/projeto não muda o destino de uma automação em execução. O escopo é
   resolvido na abertura da sessão, não consultado como “aba ativa” a cada comando.
9. Fechar um cliente de automação encerra sua conexão/lease, sem fechar o runtime global ou abas
   dos demais agentes. Fechar uma aba própria e fechar o navegador inteiro são operações distintas.
10. O perfil é gerenciado pelo runtime. Não copiar arquivos SQLite de cookies em uso nem sincronizar
    cookies periodicamente entre vários processos com perfis independentes.
11. Um login válido deve sobreviver ao fechamento do Kikito e à troca de projeto, enquanto o site
    mantiver a sessão válida. Expiração, MFA e revogação pelo provedor continuam possíveis.
12. Histórico é global, com busca, limite configurável e exclusão por item/período. Apagar histórico
    não implica apagar cookies; a UI deve separar essas operações.

## User flows

**Uso manual:** abrir Navegador no projeto A, criar abas, fazer login, abrir o projeto B e acessar
o mesmo site já autenticado. Voltar ao projeto A restaura seu conjunto de abas. Reiniciar o app
restaura metadados e navega sob demanda, sem republicar POSTs automaticamente.

**Agente:** executar o comando de abertura no próprio terminal. O comando resolve instância,
projeto e terminal, cria/reutiliza o grupo daquele agente e abre uma aba dentro do Kikito. Retorna
IDs e parâmetros de conexão; não pede que a LLM descubra porta, PID ou aba por tentativa.

**Concorrência:** agente A testa frontend, agente B testa painel administrativo e agente C trabalha
em outro projeto. Cada endpoint enxerga apenas suas páginas permitidas; ações não roubam o foco do
usuário. Popups herdam o grupo do opener. Login global permanece compartilhado.

**Intervenção humana:** “Assumir controle” interrompe a escrita do agente na aba; “Devolver ao
agente” cria/renova o lease. Fechar um terminal permite manter suas abas como grupo arquivado do
projeto; não apagar histórico ou autenticação. A política de arquivamento é configurável.

**Agente em WSL/SSH/nuvem:** resolver explicitamente onde o navegador roda e onde está o servidor
web. Fornecer relay/túnel autenticado quando suportado e explicar ausência de conexão. `localhost`
remoto não deve navegar silenciosamente para um serviço diferente na máquina local.

## UI/screens involved

Navegador como superfície de projeto no pane/editor, com opção de split ao lado do terminal.
Barra superior: abas, endereço, voltar/avançar, recarregar, nova aba, menu e indicador de agente.
Mostrar projeto e proprietário do grupo sem ocupar área excessiva. Alternar grupos manual/terminal
sem misturar páginas; a visão de projeto pode listar todos os seus grupos.

Menu: histórico global, downloads, buscar na página, zoom, DevTools, abrir no navegador externo,
restaurar aba fechada, mover aba entre grupos e assumir controle. Favoritos são melhoria posterior.
OAuth/popups, download e upload precisam funcionar antes de chamar o navegador de utilizável.

Settings > Navegador: estado do runtime; persistência global descrita claramente; controles de
histórico/cookies; automação local; clientes conectados; diagnóstico; “Copiar instruções para minha
LLM”; “Copiar configuração MCP”. Toda configuração toggleável deve ter entrada equivalente na
Command Palette, seguindo AGENTS.md. Não modificar tema compartilhado para estilizar esta tela.

## Frontend implementation notes

Adicionar `app/src/project_browser/` para estado e apresentação específicos do produto; nome final
deve ser conferido durante implementação. O navegador nativo pertence à camada de plataforma
WarpUI, em um módulo novo sob `crates/warpui/src/windowing/winit/`, com interface pequena de criação,
limites visuais, foco, navegação e fechamento. Não introduzir um trait extenso para motores ainda
hipotéticos; a segunda implementação deve justificar a abstração.

No spike Windows validar host HWND versus CompositionController antes da escolha: clipping,
menus/modais acima da webview, DPI, resize, scroll, múltiplas janelas, IME, teclado, foco, screenshots
e leitor de tela. Uma superfície nativa sobreposta não pode encobrir menus WarpUI ou capturar teclas
quando está oculta. Processar COM/thread affinity conforme a API nativa, sem bloquear renderização.

O runtime inicia apenas no primeiro uso. Manter uma configuração consistente do ambiente global.
Webviews de projetos inativos podem ficar ocultas/suspensas quando elegíveis. Não suspender uma
página com lease ativo, download, áudio ou trabalho em andamento sem política específica. Restaurar
URLs sem instanciar imediatamente todos os renderers de todos os projetos.

## Backend/API needs

Implementar um coordenador de runtime e um gateway de automação com responsabilidade por ownership,
leases, roteamento e encerramento. Integrar o gateway ao control plane existente.

Comandos a implementar, não disponíveis atualmente:

```powershell
# Reutiliza o contexto herdado deste terminal; substituto habitual de opera-play.
kikito-play tab-new http://localhost:3000
kikito-play tab-list

# Control plane: opções de seleção explícita para scripts e diagnóstico.
warpctrl browser ensure --session $env:WARP_TERMINAL_SESSION_UUID --output-format json
warpctrl browser tabs list --session $env:WARP_TERMINAL_SESSION_UUID --output-format json

# Runner fornece endpoint e credenciais temporárias ao subprocesso, sem imprimi-las.
kikito-browser exec -- node ./scripts/validate-ui.mjs
kikito-browser mcp
```

`kikito-play` é uma proposta de wrapper de compatibilidade: manter o vocabulário habitual
`tab-new`, `tab-list`, `tab-select`, `goto`, `snapshot`, `screenshot`, adaptado a versões fixadas do
cliente. Ele não deve compartilhar uma única sessão `@playwright/cli` entre terminais.
Subcomandos suportados precisam ser documentados; não prometer passar qualquer argumento do Opera.

Discovery não inclui segredos. Exemplo de resposta de `browser.ensure`, versão proposta:

```json
{
  "schema_version": 1,
  "instance_id": "opaque-instance-id",
  "project_id": "opaque-project-id",
  "terminal_session_id": "opaque-terminal-uuid",
  "browser_session_id": "opaque-browser-session-id",
  "profile_scope": "global",
  "tab_scope": "terminal",
  "cdp_url": "http://127.0.0.1:43127",
  "credential_handle": "owner-only-local-handle",
  "capabilities": {"cdp": true, "shared_auth": true, "isolated_test_contexts": false}
}
```

A porta é ilustrativa e efêmera; a sessão determina o escopo, não o número da porta. O endpoint só
aceita conexão autenticada. O runner resolve o handle, obtém credencial de curta duração e a injeta
no processo filho. Não publicar bearer token no JSON, prompt, histórico do terminal ou URL.

Exemplo futuro de Playwright no subprocesso do runner:

```javascript
const browser = await chromium.connectOverCDP(process.env.KIKITO_BROWSER_CDP_URL, {
  headers: JSON.parse(process.env.KIKITO_BROWSER_CDP_HEADERS_JSON),
});
const context = browser.contexts()[0];
const page = context.pages().find(p => p.url().startsWith('http://localhost:3000'));
if (!page) throw new Error('Abra a aba do app pelo kikito-play antes de validar.');
await page.getByRole('button', { name: 'Salvar' }).click();
```

Esse exemplo depende da capacidade negociada. `newPage`, `newContext`, tracing, screenshots e
downloads entram em uma matriz de suporte; não inferir suporte completo de `connectOverCDP`.
O wrapper deve criar abas pelo host quando o motor não permitir criação nativa pelo protocolo.
Para Puppeteer, documentar `disconnect` ao terminar. O gateway deve impedir que comandos globais
de fechamento do browser sejam repassados por uma sessão comum.

**Gateway CDP:** filtrar discovery HTTP e eventos WebSocket; mapear request IDs, session IDs,
target IDs, iframes e popups; validar ownership em attach, ativação, navegação, fechamento e respostas.
`Target.setDiscoverTargets`, `setAutoAttach`, `getTargets`, `createTarget` e attach aninhado precisam
de política explícita. Filtrar apenas `/json/list` não resolve o problema. Métodos desconhecidos
não ganham passagem irrestrita. Encerrar/revogar o lease remove inscrições e desconecta o cliente.

Cookies são compartilhados por requisito, mas uma sessão comum não recebe permissão automática
para apagar todo o perfil. Alterações em armazenamento pelo site continuam globais. Workers
compartilhados/service workers também têm alcance por origem; não vendê-los como isolados por aba.

MCP: `kikito-browser mcp` resolve o contexto do processo que o inicia. Servidor stdio por agente ou
sessão HTTP explícita; um servidor MCP único iniciado fora dos terminais não consegue inferir qual
terminal de LLM é o chamador. Oferecer ferramentas de navegação, árvore acessível, screenshot,
console, rede, interação e controle de abas com IDs. Interoperar com Playwright MCP por endpoint
escopado quando a matriz comprovar essa combinação. Não usar contexto MCP global compartilhado.

## Data model impact

Proposta de entidades novas, a integrar às migrations Diesel existentes:

- `browser_project_state`: projeto, aba/grupo selecionado e preferência de layout.
- `browser_groups`: ID estável, projeto, tipo manual/agente e vínculo estável com terminal quando há.
- `browser_tabs`: ID estável, grupo, ordem, URL, título, pin, zoom e metadados de restauração.
- `browser_history`: URL/título/horário/contagem, global, com retenção configurável.
- Downloads persistem metadados mínimos; arquivos ficam no destino escolhido, fora do perfil.

IDs de targets CDP, endpoints e leases são transitórios e não restaurados como se continuassem
válidos. Reconciliar IDs persistentes com novos targets no restart. A exclusão de grupo/projeto
não deve cascatear para histórico ou dados do runtime. Cookies, IndexedDB e demais dados de sites
permanecem no perfil do motor; não duplicar essas bases na persistência de aplicação.

## State management impact

Separar três estados: runtime global; grupos/abas por projeto; conexões/leases por agente. O runtime
é singleton coordenado entre janelas e instâncias compatíveis. No WebView2, mesma UDF e mesmo perfil
significam mesmo armazenamento; ambientes com a mesma UDF precisam de opções compatíveis. No CEF,
respeitar o singleton do diretório de cache. Não lançar dois processos independentes como se
pudessem escrever livremente no mesmo perfil.

Uma máquina de estados cobre inicialização, pronto, desconectado, falha recuperável e encerramento.
Eventos nativos atualizam entidades por handles e contexto WarpUI. Persistência assíncrona de
metadados não deve bloquear a thread de UI. Toda criação de aba define ownership antes de expô-la
no protocolo; popups não podem aparecer sem grupo durante uma corrida de eventos.

## Validations

Validar URL/esquema, contexto de terminal e vínculo ao projeto, escopo de lease, origem de popups,
capacidade do motor e versão do cliente. Fora do Kikito, exigir seleção explícita se houver ambiguidade.
Não escolher o terminal em foco como fallback silencioso. Resolver mapeamento entre UUID do shell,
pane e projeto no servidor, inclusive após split/restart e mudança do diretório atual.

Aceitar HTTP/HTTPS e páginas internas controladas. Downloads, `file://`, protocolos externos e
certificados inválidos usam políticas próprias. Não tornar páginas web capazes de executar o CLI
do terminal ou acessar o broker por uma ponte JavaScript privilegiada.

## Permissions and access rules

Reutilizar o modo de automação/Scripting e sua revogação. Escolher a sessão por terminal por padrão,
com concessão explícita para compartilhar aba. CDP é acesso poderoso ao perfil autenticado: expor
apenas em loopback com credencial, validação de Host/Origin e escopo. O endpoint cru do motor não
deve ser o endpoint entregue aos agentes. Porta local não equivale a autenticação.

O broker existente autentica o usuário do sistema, não a confiabilidade de cada aplicação rodando
como ele. O isolamento prometido é operacional entre sessões autorizadas, não sandbox de código
hostil executado na mesma conta do Windows. Perfil compartilhado também não isola efeitos do site.

Permissões de câmera, microfone, clipboard e dispositivos são por site, com interface nativa e
origem visível. Não habilitar Node/IPC do aplicativo em páginas remotas. Um segredo de CDP nunca
é parte do texto copiado em “instruções para LLM”.

## Edge cases

- Dois agentes no mesmo domínio alteram conta/cookies: compartilhar tem efeito global e a UI deve
  explicá-lo. Para contas independentes, um modo de teste isolado opcional muda deliberadamente a regra.
- Dois apps usam a mesma origem `localhost:3000`: cookies/storage podem colidir; orientar portas ou
  hosts diferentes, sem anunciar isolamento que o perfil global não fornece.
- Popups de OAuth, MFA, WebAuthn/passkeys, uploads e diálogos do sistema precisam de ownership e
  fila de interação; não disparar diálogos globais concorrentes sem identificação.
- Fechar/recriar terminal, renomear projeto, mover organização, múltiplas janelas e excluir projeto
  não podem realocar abas para um agente diferente.
- Atualizar runtime ou crash exige recriar targets e reconectar por IDs estáveis; não repetir cliques
  ou submissões automaticamente após reconexão.
- Usuário navegando e agente automatizando a mesma aba: pausar o lease em takeover, em vez de
  alternar foco a cada ação.

## Error states and fallback behavior

Exibir estados distintos para runtime ausente, inicializando, navegação falhou, TLS inválido,
renderer caiu, conexão CDP expirou, sessão ambígua e método não suportado. Preservar URLs/metadados
ao recuperar falha. Um crash de renderer não deve fechar todos os projetos nem o terminal.

Login Google é gate de produto. Google documenta restrições a OAuth em user agents embutidos;
persistir cookies não remove essa restrição. Login manual em Google/Facebook, popup de login e
“Entrar com Google” precisam ser experimentados no motor escolhido com o usuário presente, sem
registrar credenciais. CEF também não recebe aprovação automática por usar Chromium.

Abrir autenticação no navegador externo pode ser saída suportada para um fluxo OAuth específico,
mas não autentica automaticamente um site genérico dentro da webview, nem compartilha o perfil do
Opera. Se o motor falhar nesse requisito, registrar o resultado e revisar a escolha de motor/fluxo;
não marcar a feature completa ou contornar bloqueios falsificando identidade do navegador.

## Analytics/events tracking needs

Métricas locais de diagnóstico: tempo de inicialização/attach, navegação, erro de protocolo,
renderer crash, uso de memória e quantidade de páginas/leases. Não registrar cookies, DOM, URLs
com tokens, corpos de rede ou conteúdo de conta. Telemetria remota não é requisito da feature.
Se adicionada depois, seguir `add-telemetry` e `logging-and-error-reporting`.

## Accessibility requirements

Barra e abas navegáveis por teclado e leitor de tela; nomes de controles e foco visível. Definir
Ctrl+L, Ctrl+T, Ctrl+W, Ctrl+Shift+T, recarregar, busca e alternância de abas sem capturar atalhos do
terminal quando a webview não tem foco. Oferecer saída de foco da página para o chrome do Kikito.
Validar zoom, alto contraste, DPI e árvore acessível do conteúdo nativo; screenshot sozinho não
comprova acessibilidade. Indicador de controle humano/agente deve ter texto, não apenas cor.

## Acceptance criteria

- [ ] Login em site de teste no projeto A está disponível no B e em outra organização, inclusive
  após reiniciar o app, respeitada a validade da sessão do site.
- [ ] Abas abertas de A não aparecem como abas de B; renomear/mover projeto preserva a associação.
- [ ] Quatro agentes simultâneos, incluindo dois no mesmo projeto, criam/navegam/fecham suas abas
  sem alterar seleção, navegação ou conexão dos outros.
- [ ] Discovery, auto-attach, eventos de popup/iframe e requests com IDs de outra sessão não permitem
  controlar páginas alheias. Fechar cliente não encerra o runtime global.
- [ ] Playwright consegue executar o fluxo real no conteúdo que o usuário vê, com árvore acessível,
  clique, formulário, screenshot, console e rede. Matriz explicita capacidades não suportadas.
- [ ] Login Google/Facebook e OAuth com popup foram exercitados no motor escolhido; bloqueios
  são resolvidos por fluxo compatível ou continuam pendências explícitas de produto.
- [ ] CLI resolve o terminal de origem sem argumentos manuais em uso habitual; ambiguidade produz
  erro útil. Novos terminais obtêm contexto sem reiniciar toda a aplicação.
- [ ] MCP funciona em pelo menos dois terminais independentes e a integração por CLI funciona sem MCP.
- [ ] Desativar automação revoga conexões; dados de sites e histórico continuam sob controle do usuário.
- [ ] Resize, DPI, menus sobrepostos, IME, foco, uploads, downloads e leitor de tela funcionam no host.
- [ ] Crash/restart preservam metadados e perfil; retomada não repete operações com efeito colateral.
- [ ] Medições de CPU/RAM/inicialização são comparadas ao Opera nas mesmas páginas; custo de dez
  abas restauradas sob demanda não equivale a dez renderers iniciados compulsoriamente.

## Implementation checklist

### Frontend

- [ ] P0: host mínimo de webview em janela WarpUI para validar composição, entrada e acessibilidade.
- [ ] P1: pane do navegador, chrome mínimo, grupos de projeto/agente, foco e popups.
- [ ] P2: histórico/downloads, restauração e gestão de memória.
- [ ] P3: Settings, Command Palette, diagnóstico e instruções copiáveis para LLM.

### Backend

- [ ] P0: spike de perfil global, login e CDP antes da decisão final de motor.
- [ ] P1: runtime coordenado e criação/fechamento de abas com ownership.
- [ ] P2: gateway CDP, leases, matriz de suporte e reconexão.
- [ ] P3: wrappers CLI/MCP com versões fixadas e checagem de capacidades.

### Data / Contracts

- [ ] IDs estáveis e migrations novas para grupos, abas, histórico e seleção.
- [ ] Catálogo/protocolo local control para browser.ensure/open/list/close/attach/revoke.
- [ ] Mapeamento UUID do terminal → pane → projeto → sessão de automação.
- [ ] Descriptor sem segredos e contrato de credenciais temporárias do runner.

### Permissions

- [ ] Respeitar Scripting; revogar leases/conexões quando desabilitado.
- [ ] Cobrir discovery HTTP, WebSocket, auto-attach e comandos globais no gateway.
- [ ] Definir tomada de controle, permissões por site e política de limpeza global.

### Analytics

- [ ] Medir desempenho local com cenário reprodutível e comparar a baseline Opera.
- [ ] Evitar conteúdo autenticado e segredos em diagnósticos e artefatos.

### Tests

- [ ] Testes de modelo para ownership, identidade, mudança de organização e restauração.
- [ ] Testes do gateway com clientes CDP reais e tentativas cruzadas, incluindo sessão desconectada.
- [ ] Integração visual GUI e matriz Playwright/Puppeteer/MCP com versões fixadas.
- [ ] Validação manual de login/SSO, WebAuthn, seletor de arquivos e permissões nativas.

## Testing checklist

- [ ] Unit tests: regras de associação, leases, routing e retenção de histórico.
- [ ] Integration tests: runtime, persistência, restart, quatro agentes, revogação e runtime compartilhado.
- [ ] E2E/smoke: app local completo em pane real, sem usar somente browser externo como evidência.
- [ ] Validation scenarios: URLs, sessão fora do terminal, capabilities, conta expirada e porta ocupada.
- [ ] Permission scenarios: acesso cruzado, fechamento global, nova conexão após revogação e Host/Origin.
- [ ] Loading/error/empty states: runtime ausente, projeto sem abas, crash e conexão perdida.
- [ ] Edge cases: OAuth popup, iframe fora do processo, workers, takeover, DPI e WSL/localhost remoto.

Na implementação, usar as skills de GUI/testes e a ordem do AGENTS.md: testes relevantes, lint/checks
direcionados e formatação ao final. Não rodar presubmit completo sem pedido. Não escrever testes
neste estágio de especificação nem alegar que a compatibilidade do runtime foi comprovada.

## Risks/dependencies

**Gates antes de fechar a stack:** autenticação Google em navegador embutido; criação de abas e
auto-attach CDP com ownership; composição nativa no WarpUI; peso real em RAM/CPU. Se um gate falhar,
a etapa seguinte é reduzir a incerteza com outra prova, não expandir a UI sobre uma base inadequada.

O checkout já contém alterações extensas de Git. A tentativa de teste do app na tarefa anterior
falhou por matches de `CodeSource::GitDiff` e `IPaneType::GitDiff`. Não tratar isso como falha desta
especificação nem incluir reparos paralelos silenciosamente em uma implementação de navegador.

Fontes primárias consultadas em 30/11/2026:

- [VS Code: Integrated Browser](https://code.visualstudio.com/docs/debugtest/integrated-browser):
  armazenamento global/workspace, histórico, permissões e integração ao editor.
- [VS Code: Browser Tools](https://code.visualstudio.com/docs/agents/run/browser-tools):
  interação autônoma, contexto de páginas e sessões de agente.
- [Microsoft: WebView2 process model](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/process-model):
  relação entre ambiente, UDF, processo de browser e renderers.
- [Microsoft: user data folders](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/user-data-folder):
  persistência e uso compartilhado de UDF.
- [Microsoft: WebView2 APIs](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/overview-features-apis?tabs=win32cpp):
  composição, CDP, suspensão e recursos da plataforma.
- [Playwright: WebView2](https://playwright.dev/docs/webview2) e
  [connectOverCDP](https://playwright.dev/docs/api/class-browsertype#browser-type-connect-over-cdp):
  conexão ao runtime e limitações de fidelidade.
- [Playwright MCP: opções](https://github.com/microsoft/playwright.dev/blob/main/mcp/configuration/options.mdx):
  CDP endpoint, headers, transporte e compartilhamento de contexto.
- [browser-use: profile](https://github.com/browser-use/browser-use/blob/main/browser_use/browser/profile.py):
  parâmetro de conexão `cdp_url`.
- [CEF: arquitetura](https://github.com/chromiumembedded/cef/blob/master/docs/architecture.md) e
  [configurações](https://github.com/chromiumembedded/cef/blob/master/include/internal/cef_types.h):
  bootstrap Chrome, perfil persistente e singleton de cache.
- [Wry](https://github.com/tauri-apps/wry): motores nativos diferentes por plataforma.
- [Google: OAuth em embedded webviews](https://developers.googleblog.com/en/upcoming-security-changes-to-googles-oauth-20-authorization-endpoint-in-embedded-webviews/)
  e [erro disallowed_useragent](https://developers.google.com/identity/protocols/oauth2/javascript-implicit-flow):
  restrições de autenticação; não prova de aprovação de nenhum dos motores candidatos.
- [CDP: Target](https://chromedevtools.github.io/devtools-protocol/tot/Target/):
  descoberta, contexts, criação/attach e eventos que precisam de roteamento.
- [Puppeteer: disconnect](https://pptr.dev/api/puppeteer.browser.disconnect):
  desconexão de cliente sem encerrar processo.

As comparações acima são análise de arquitetura a partir dessas fontes e do código local, não
resultado de benchmarks ou testes de autenticação feitos nesta tarefa. Para Obscura, a evidência
é a ajuda do executável local: não associar automaticamente esse binário a Lightpanda ou outro
projeto de nome semelhante, nem transferir garantias de compatibilidade entre eles.

## Open Questions

- Confirmar grupos próprios por terminal/agente quando dois agentes trabalham no mesmo projeto.
- Confirmar Windows como primeira plataforma versus entrega simultânea em três sistemas.
- Qual comportamento de Google é indispensável no primeiro marco: login em sites Google,
  “Entrar com Google” em terceiros, ou ambos? O gate inclui ambos provisoriamente.
- Extensões, senha salva/autofill e contas independentes por site são etapas futuras ou exigências
  imediatas? Não confundir persistência de login com esses recursos.
- Quais clientes/versões devem integrar a primeira matriz além de Playwright e do wrapper habitual?
- Quando houver um agente realmente remoto, qual transporte já autorizado poderá ligar sua sessão
  à instância local e encaminhar o servidor web de desenvolvimento?

## Assumptions

- Windows primeiro é a proposta, não uma decisão confirmada; outras plataformas não são prometidas
  apenas por existir uma biblioteca Rust multiplataforma.
- Abas próprias por terminal/agente dentro do projeto são a proposta padrão para resolver disputa.
- Sem resposta às perguntas opcionais nesta pesquisa, registrar as propostas em vez de considerá-las
  aprovadas. Motor e detalhes de integração permanecem condicionados aos gates.
- O usuário autorizou iniciar o desenvolvimento desta especificação. Isso não implica instalação
  de skill, alteração do `opera-play`, migração do perfil Opera ou atualização do app instalado.
- Persistência global é local ao perfil do Kikito nesta máquina, com a semântica normal dos sites.

## Pesquisa de reaproveitamento — 01/12/2026

A pedido do usuário, foram comparados projetos GitHub em Rust e componentes de embedding/UI.
A análise, fontes e proposta de encaixe visual estão em
[github-reuse-research.md](../docs/project-browser/github-reuse-research.md). A pesquisa não
altera a regra de perfil global com abas por projeto/terminal nem aprova uma troca de motor.
