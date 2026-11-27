# Paridade do Source Control do Kikito com o VS Code

## Objective

Transformar o painel Git existente em uma superfície completa para arquivos, commits, referências,
repositórios e worktrees, com a aparência e os comportamentos observados nas três imagens do usuário.
Entregar primeiro, em uma mudança independente, autocomplete de caminhos com `*front` no terminal.

## Business context

O usuário precisa trabalhar no Kikito sem voltar ao VS Code para consultar commits, comparar versões,
gerenciar worktrees ou completar diretórios. A existência de uma operação Git no backend não prova
paridade: descoberta, contexto, teclado, feedback e segurança da operação fazem parte da entrega.

## Repository context relevant to the feature

Auditoria estática em 26/11/2026. A referência local é VS Code 1.148.0, extensão Git embutida 10.0.0,
em `C:/Users/Marcos/AppData/Local/Programs/Microsoft VS Code/661626d0e7/resources/app`.
O inventário completo de `contributes` do Git foi capturado em
`target/vscode-git-contributions.json`; preservar uma cópia versionada desse inventário quando
iniciar a implementação da paridade. Esse arquivo em target é evidência local, não contrato permanente.

As imagens também incluem extensões instaladas: GitLens 19.6.1, Git History 0.6.20 e Claude Code
2.1.332. Git Graph 1.30.0 também está instalado; isso não prova que o gráfico das imagens seja dele.
Não atribuir todas as ações ao Code-OSS nem copiar código dessas extensões sem avaliar sua licença.
Os menus locais confirmam `git.viewFileHistory` do Git History, `gitlens.copyPatchToClipboard:scm`
e `claude-vscode.addToChat`. A origem exata de Add to Chat/Explain Changes do gráfico ainda precisa
ser identificada antes de escolher um componente para reaproveitar.

Fontes públicas complementares, cuja versão pode diferir da instalação:

- https://code.visualstudio.com/docs/sourcecontrol/overview
- https://code.visualstudio.com/docs/sourcecontrol/branches-worktrees
- https://code.visualstudio.com/docs/sourcecontrol/history
- https://github.com/microsoft/vscode/tree/main/extensions/git
- https://github.com/microsoft/vscode/tree/main/src/vs/workbench/contrib/scm

### Reuse candidates

- `app/src/workspace/view/local_workspace/source_control/`: `changes.rs`, `graph.rs`, `refs.rs`,
  `commit.rs`, `extras.rs`, `diff.rs`. Estender estes componentes.
- `source_control/mod.rs`: `GitPanelState`, `SourceControl`, confirmações e estados de operação.
- `app/src/workspace/view/local_workspace/mod.rs`: `git_file_menu`, `git_sync_menu`.
- `app/src/workspace/view/local_workspace/context_menu.rs`: renderer compartilhado de menus;
  verificar suporte a teclado e submenus antes de estender.
- `ws_style.rs`: estados de mouse estáveis e overlays. Botões usam temas compartilhados existentes.
- `crates/warpui_core/src/elements/gui/resizable.rs`: `Resizable`, `ResizableStateHandle` e
  `ResizeDirection` já suportam resize horizontal/vertical com limites e callbacks.
- `crates/warpui_core/src/elements/gui/drag_resize.rs`: `DragResizeElement` e `DragResizeHandle`
  são alternativas existentes para arraste vertical; escolher uma abstração por divisória.
- `app/src/workspace/action.rs`: ações tipadas existentes; `app/src/workspace/view.rs`: handlers.
- `app/src/local_git/`: descoberta, status, histórico, diff, operações tipadas, erros e testes reais.
- Worktrees já têm fluxo global em `Workspace::handle_new_worktree_submit`,
  `open_worktree_in_repo`, `app/src/tab_configs` e `app/src/util/git.rs`. Falta a ligação do ciclo
  completo de worktrees ao painel de Source Control; não criar um segundo sistema de sessões.
- `crates/warp_completer/src/completer/engine/path.rs`: enumeração de caminhos.
- `crates/warp_completer/src/completer/suggest/mod.rs`: filtragem, highlights e resultado de Tab.
- `crates/fuzzy_match`: wildcard matcher existente; avaliar reutilização antes de outro matcher.
- `app/src/terminal/input.rs`: integração entre sugestões, Tab, shell nativo e editor de comando.

## Scope

Prioridades: P0 autocomplete urgente; P1 interação e fidelidade visual; P2 operações contextuais e
worktrees; P3 recursos adicionais identificados no inventário. A tabela indica evidência de código,
não validação visual da aplicação em execução. “Parcial” inclui backend pronto sem a interação alvo.

| Área / recurso da referência | Estado no Kikito | Entrega necessária | Prioridade |
|---|---|---|---|
| Arrastar a largura do painel | Ausente: `panel_width` limita a 300–380 px | Splitter, limites e persistência | P1 |
| Arrastar altura entre mudanças e gráfico | Ausente: coluna em um único scroll | Splitters e regiões com scroll independente | P1 |
| Recolher seções e mostrar contadores | Existe em código | Verificar visual, teclado e preservação do tamanho | P1 |
| Hover de arquivo/commit | Parcial: fundo de hover | Seleção consistente, ações ao hover, texto completo | P1 |
| Tooltip dos ícones | Parcial em `extras::tool_button` | Cobrir todos os controles; delay e limites da janela | P1 |
| Popover rico de commit (imagem 2) | Ausente: detalhes expandem inline | Autor, data, mensagem, estatísticas, refs e links interativos | P1 |
| Menu contextual de commit (imagem 1) | Ausente no `graph_row` | Menu ancorado no ponteiro com alvo estável | P1 |
| Menu contextual de referências | Parcial: ações de branches separadas | Menu por badge/branch/tag e seus estados | P1 |
| Menu contextual de arquivo (imagem 3) | Parcial: cinco ações | Completar conforme as linhas abaixo | P1 |
| Open Changes / Open File | Existe diff no clique e abrir arquivo no menu | Acrescentar Open Changes explícito e atalhos | P1 |
| Open Changes With | Ausente no menu local | Seletor apenas para visualizadores disponíveis | P3 |
| Open File (HEAD) | Ausente | Abrir revisão somente leitura, incluindo arquivo removido | P2 |
| Open on Remote (Web) | Parcial: URL de commit GitHub | URL por arquivo/revisão e provedores suportados | P2 |
| File History | Ausente na superfície local | Histórico por caminho com renames e abrir revisão | P2 |
| Stage / Unstage no menu do arquivo | Backend e botões existem; menu incompleto | Respeitar grupo e índice do alvo | P1 |
| Discard Changes | Existe com confirmação | Diferenciar staged/unstaged/untracked; revisar menu staged | P1 |
| Stash Changes por arquivo/seleção | Ausente | Backend com paths e confirmação do escopo | P2 |
| Add to .gitignore | Existe no menu | Aplicabilidade, escape do padrão e refresh | P1 |
| Reveal in File Explorer / Explorer View | Ausente no menu | Integrar navegador de arquivos do SO e árvore local | P2 |
| Copy Relative Path | Existe | Verificar múltiplos repos e separadores | P1 |
| Copy Changes (Patch) | Ausente | Patch correto por índice/worktree/seleção | P2 |
| Share | Ausente | Mapear ações locais úteis; serviços externos são opcionais | P3 |
| Claude Code: Add to Chat | Ausente no menu local | Anexar contexto ao agente do Kikito, sem enviar automaticamente | P2 |
| Abrir alterações de commit | Parcial: lista de arquivos do commit | Diff commit/pai por arquivo, tratando merge/root | P2 |
| Open on GitHub do commit | Existe backend/ação | Disponibilizar no menu e popover; detectar remoto válido | P1 |
| Checkout / Checkout Detached | Backend existe | Menus de ref e commit; aviso de detached HEAD | P2 |
| Create Branch a partir do commit | Existe backend/ação | Menu no commit e validação de nome | P2 |
| Delete Branch | Existe confirmação | Menu da ref; bloquear branch ativa/em outra worktree | P2 |
| Create / Delete Tag | Backend existe | Menus de commit/ref e confirmação adequada | P2 |
| Cherry Pick / Revert | Backend existe | Menus no commit e fluxo de conflitos/abortar/continuar | P2 |
| Compare with Remote | Ausente na superfície | Resolver upstream do contexto e abrir comparação | P2 |
| Compare with Merge Base | `merge_base` existe, UI ausente | Base calculada e intervalo explícito | P2 |
| Compare with… / seleção de duas refs | Ausente | Picker pesquisável, sentido da comparação e swap | P2 |
| Copy Commit Hash | Backend genérico de clipboard | Ação contextual com hash completo | P1 |
| Copy Commit Message | Apenas `subject` no `LocalCommit` | Buscar mensagem completa incluindo corpo | P2 |
| Add to Chat / Explain Changes do commit | Ausente no gráfico | Contexto de commit/diff e fluxo explícito do agente | P2 |
| Gráfico com lanes e badges local/remoto | Existe | Revisar merges, cores, espaçamento e refs truncadas | P1 |
| Autor/data nas linhas do gráfico | Parcial: metadados ficam nos detalhes expandidos | Composição de colunas como a referência, truncamento e largura ajustável | P1 |
| Filtro do gráfico | Parcial: só HEAD/todos | Repo/ref/upstream, busca e indicação do filtro | P2 |
| Incoming/outgoing no gráfico | Parcial: ahead/behind no repo | Distinguir commits locais/remotos e sincronizar a ref correta | P2 |
| Histórico paginado | Existe Load More | Manter scroll/seleção, loading e evitar duplicatas | P1 |
| Fetch/Pull/Push/Publish no cabeçalho | Parcial: operações e menu existem | Estados por repo, upstream e feedback de progresso | P1 |
| Multi-repositório | Parcial: lista e repo ativo | Estado/commit input/scroll independentes por repo | P2 |
| Listar linked worktrees fora da pasta do projeto | Sem integração no painel | `git worktree list --porcelain -z`, relacionamento com repo comum | P2 |
| Criar worktree por branch/commit | Fluxo global existe | Integrar menu do painel ao fluxo existente | P2 |
| Abrir worktree no Kikito | Fluxo global existe | Ativar/criar projeto/sessão apontando ao caminho escolhido | P2 |
| Abrir worktree em outra janela | Sem integração no painel | Ação explícita preservando a janela de origem | P2 |
| Remover worktree | Ausente em `local_git::GitOperation` | Verificar dirty/lock/branch, confirmar caminho e executar Git | P2 |
| Copiar hash/branch/caminho da worktree | Ausente no painel | Menu da worktree com campos reais | P2 |
| Lock/unlock/prune de worktrees | Sem evidência na referência das imagens | Avaliar no inventário; não confundir com remoção | P3 |
| Stash apply/pop/drop | Existe | Menus, preview e contexto por repo | P2 |
| Stash staged / selecionados / mensagem | Parcial: stash com include_untracked | Estender contrato e UI | P2 |
| Diff e stage por hunk | Existe | Validar arquivos renomeados, binários e hunk obsoleto | P2 |
| Stage por linha / diff lado a lado | Sem evidência de paridade na superfície | Auditoria específica do editor de diff | P3 |
| Merge/rebase/continuar/abortar | Backend e banner existem | Estados exatos por operação e conflitos | P2 |
| Editor de merge de três vias | Sem paridade demonstrada: ações ours/theirs não equivalem ao editor | Planejar base/current/incoming/result no editor existente | P3 |
| Árvore/lista, ordenação e seleção múltipla de mudanças | Sem paridade demonstrada na lista atual | Agrupar por pasta, ordenar e executar ações no conjunto selecionado | P2 |
| Navegação integral por teclado | Parcial: renderer de menu trata Escape, não setas/Enter | Setas, Enter, contexto e foco acessível | P1 |
| Loading/erro/vazio por região | Parcial: flags e erro gerais | Estado por recurso/repo com retry e sem bloquear painel | P1 |

### Inventário adicional dos submenus do Git embutido

Além dos menus das imagens, o manifesto local expõe as seguintes famílias. Elas fazem parte da
auditoria de paridade; opções especializadas não devem aparecer antes de terem implementação real.
`NoVerify` e `Signed` abaixo são variantes explícitas do VS Code, não recomendações de uso.

| Submenu | Comandos observados | Cobertura atual / lacuna |
|---|---|---|
| `git.commit` | commit, commitAll, commitStaged e variantes Amend, Signed, NoVerify; rebaseAbort, undoCommit | commit/amend/undo existem; variantes Signed/NoVerify e combinação de escopos exigem decisão e implementação explícita |
| `git.changes` | cleanAll, stageAll, unstageAll | Backend existente; validar paridade do agrupamento e confirmação |
| `git.pullpush` | fetch, fetchAll, fetchPrune, pull, pullFrom, pullRebase, push, pushForce, pushTo, pushToForce, sync, syncRebase | Fetch/pull/push/rebase/force-with-lease existentes; seleção de destino e syncRebase precisam de auditoria específica; não trocar force-with-lease por force silenciosamente |
| `git.branch` | branch, branchFrom, deleteBranch, deleteRemoteBranch, merge, publish, rebase, renameBranch | Operações equivalentes em grande parte existem; publicação/upstream, menus contextuais e branch ocupada em worktree precisam validação |
| `git.remotes` | addRemote, removeRemote | Backend existente; revisar formulário, validação e seleção do repo |
| `git.stash` | stash, stashIncludeUntracked, stashStaged, stashView, stashApply, stashApplyLatest, stashPop, stashPopLatest, stashDrop, stashDropAll | Push/apply/pop/drop existem; staged/view/dropAll/latest e escopo por arquivo não têm paridade completa |
| `git.tags` | createTag, deleteTag, deleteRemoteTag, pushTags | Create/delete local/push existem; delete remoto ausente |
| `git.worktrees` | createWorktree, openWorktree, openWorktreeInNewWindow, deleteWorktree2 | Fluxos globais parcialmente reutilizáveis; painel e remoção ainda precisam implementação |
| `scm/resourceGroup/context` | stageAllMerge, stageAllTracked, stageAllUntracked, cleanAllTracked, cleanAllUntracked, viewChanges, viewStagedChanges, viewUntrackedChanges, unstageAll | Há grupos separados no renderer; seleção de escopo, menu do grupo e abrir todos os diffs precisam auditoria/implementação |
| `scm/resourceFolder/context` | stage, unstage, clean, ignore | Árvore por diretório, seleção de pasta e menu de pasta precisam implementação |
| `scm/sourceControl` | close, closeOtherRepositories, openWorktree, openWorktreeInNewWindow, deleteWorktree2 | Menu do repositório e gestão de visibilidade ausentes na superfície atual |
| `scm/history/title` | fetchAll, pullRef, pushRef, publish | Operações gerais existem; contexto da ref selecionada precisa integração |
| `scm/artifactGroup/context` | repositories.createBranch, createTag, stash, createWorktree | Criar menus nos grupos de artefatos, reutilizando handlers existentes |
| `scm/artifact/context` | checkout, checkoutDetached, merge, rebase, createFrom, deleteBranch, deleteTag, compareRef, operações de stash e worktree, cópia de nomes/hash/path | Operações centrais parcialmente existentes; menus tipados, comparar refs e worktrees incompletos |
| `scm/change/title` | stageChange, revertChange, unstageChange | Stage/unstage hunk existem; revert de hunk e seleção por linha precisam auditoria específica |
| `scm/title` e `scm/repository` | refresh, clone, checkout e submenus acima; showOutput | Refresh/checkout existem; clone e saída Git na superfície local requerem auditoria própria |

Complementos observados nas extensões do usuário: GitLens adiciona comparações com revisões,
histórico de arquivo/pasta, patch, stash selecionado, abrir remoto e share; Git History adiciona
histórico de arquivo; Claude Code adiciona anexar arquivo ao chat. A tabela principal prioriza os
comportamentos efetivamente capturados. Não presumir equivalência com todos os recursos pagos ou
remotos dessas extensões.

## Out of scope

Compatibilidade geral com VSIX, substituição do WarpUI por Electron, Marketplace e serviços pagos
de terceiros. Implementar o comportamento útil de Share/AI no Kikito sem assumir licença ou
disponibilidade dos serviços das extensões. Esta entrega mapeia Git; não declara sua paridade pronta.

## Business rules

1. Alvo de uma ação inclui repositório, caminho e revisão/grupo. Trocar seleção não muda esse alvo.
2. Cada worktree tem índice, HEAD e arquivos próprios; compartilhar o git common dir não permite
   misturar status, staging ou mensagens de commit entre worktrees.
3. Abrir menu/popover não executa comando mutável, checkout nem envio ao agente.
4. Ações indisponíveis são ocultadas ou desabilitadas com razão; sem opções decorativas sem handler.
5. Remoção de worktree não equivale a excluir projeto. Nunca usar exclusão recursiva de pasta como
   substituto de `git worktree remove`; mostrar o caminho absoluto e proteger a árvore principal.
6. Checkouts, descartes, remoções, force push e perda de stash usam confirmação apropriada.
7. Cada operação mutável usa `GitOperation`, `command` e as regras de sincronização existentes.

## User flows

1. Redimensionar painel e mudanças/gráfico; recolher/expandir; reabrir e conservar dimensões.
2. Hover de commit abre popover; mover cursor ao popover mantém links clicáveis; Escape fecha.
3. Botão direito em commit/ref/arquivo/worktree abre menu no ponto clicado; ação usa aquele alvo.
4. Selecionar arquivo staged abre diff de índice; unstaged abre diff de worktree; HEAD é readonly.
5. Comparar commit com upstream/base/outra ref abre diff com os dois lados identificados.
6. Listar worktrees, criar outra branch, abrir outra sessão, revisar mudanças independentes e remover
   uma worktree limpa mediante confirmação; preservar sessões de outras worktrees.
7. No terminal, `cd *front` + Tab preenche a primeira pasta correspondente; cada novo Tab substitui
   pela próxima pasta da busca original, retornando à primeira ao final. Shift+Tab percorre no
   sentido inverso. Enter executa o comando já preenchido. Opções como `-db` não são candidatos de
   caminho, e uma edição manual invalida a lista original quando altera a consulta.

## UI/screens involved

Painel Source Control, gráfico, menus e submenus, popover de commit, picker de refs, editor de diff,
histórico de arquivo, modal de worktree existente e menu de completions do terminal.

Pixel perfect exige baseline de captura com mesma resolução, escala DPI, fonte, tema e dimensões.
As três imagens parciais são referência de conteúdo/interação; medidas não observáveis ainda são
pendências de captura, não números inventados. Registrar altura das linhas, gaps, divisórias,
padding, ícones, raios, sombra, cores, truncamento e estados normal/hover/foco/seleção/disabled.

## Frontend implementation notes

- Substituir largura derivada fixa por estado de splitter; separar viewport de mudanças e gráfico.
- Reutilizar os componentes WarpUI de resize/overlay/menu já disponíveis; manter MouseStateHandle
  estável, criado fora de render e identificado por repo+tipo+alvo. Não alterar temas compartilhados.
- Menus de arquivo precisam carregar o grupo de origem; o contrato atual só leva path/untracked.
- O renderer compartilhado não modela itens disabled nem submenus em `MenuItem`; estender o
  contrato e sua navegação antes de reproduzir os submenus das imagens.
- Definir alvos tipados File/Commit/Ref/Repository/Worktree, com contexto do repo no dispatch.
- O popover precisa de delay, cancelamento, foco, ponte entre alvo/overlay e reposicionamento na borda.
- Formulários de branch/tag/worktree validam no submit e exibem erro no campo; botões indicam pending.
- Gráfico e histórico preservam seleção por hash; listas de arquivos selecionam por caminho+grupo.
- No autocomplete, corrigir tanto geração quanto filtro pós-geração e índices de highlight.

## Backend/API needs

Não há API HTTP nova. Estender o serviço local com operações tipadas para worktrees, revisões,
estatísticas do commit, mensagem completa, histórico por arquivo, comparações e patches selecionados.
Propostas internas, ajustáveis às convenções do serviço:

```rust
Worktree { path: PathBuf, head: String, branch: Option<String>, locked: Option<String>, prunable: Option<String> }
CommitDetails { hash: String, message: String, files_changed: usize, insertions: usize, deletions: usize }
Comparison { repository: PathBuf, base: String, target: String }
```

Usar parsers de saída NUL-delimited sempre que caminhos puderem conter espaços/newlines. Argumentos
Git não passam por shell concatenado; revisões e paths precisam de delimitadores e validação.
Respostas assíncronas carregam identidade do repo e geração para descartar resultados obsoletos.

## Data model impact

`LocalCommit` hoje não inclui mensagem completa nem estatísticas. Preferir detalhes carregados sob
demanda por hash. Criar modelo de worktrees ligado à identidade do git common dir e ao caminho de
cada árvore. Guardar dimensões no mecanismo de preferências existente; não abrir nova base de dados.

## State management impact

Separar estado por repo/worktree: seleção, commit input, operação pendente, erros, scroll e cache.
Adicionar dimensões, alvo do menu, alvo do popover e geração de request a `GitPanelState` ou modelo
adjacente. Não manter referências de entidade removida ao excluir projeto ou worktree.

## Validations

Validar nomes/refs com Git, caminho de destino inexistente/válido, worktree principal protegida,
branch já usada em outra worktree, arquivos dirty, upstream ausente, remote sem URL web, permissões
e versão do Git para operações opcionais. Revalidar estado imediatamente antes de comando destrutivo.

## Permissions and access rules

Usar Git e credenciais locais existentes. Upload/share/envio ao agente precisa de ação explícita.
Não executar operações mutáveis para validar menus ou gerar capturas; usar repositórios descartáveis.

## Edge cases

Repo vazio/unborn, detached HEAD, root commit, merge com múltiplos pais, upstream removido, renames,
nomes Unicode, espaços/apóstrofos, arquivos deletados/binários, symlinks, worktree fora da raiz do
projeto, `.git` arquivo, worktree locked/prunable, WSL e respostas concluídas após troca de projeto.
Autocomplete: múltiplos/nenhum resultado, `*front*`, prefixo de diretório, arquivo versus pasta,
case-insensitive, espaços, Unicode e nomes que contêm caracteres especiais.

## Error states and fallback behavior

Cada seção mostra loading/erro/retry sem apagar dados válidos de outras seções. Timeout cancela a
consulta, não mata o terminal. Falha em checkout/remove/stash mantém estado recuperável e contexto.
Configuração de tamanho inválida é limitada ao viewport. Popover sem estatísticas mostra os dados
disponíveis e oferece retry; sem valores fictícios. Sem wildcard match, Tab não altera o comando.

## Analytics/events tracking needs

Nenhum evento novo obrigatório para esta entrega. Se necessário medir uso, seguir a skill de
telemetria; nunca incluir paths, mensagens de commit, remoto privado ou código nos eventos.

## Accessibility requirements

Foco visível, tab order previsível, menus operáveis por teclado, Escape devolve foco ao alvo,
Shift+F10/menu key, nomes acessíveis e nenhuma ação disponível apenas em hover. Splitters têm
cursor adequado, hit area e ajuste por teclado; cores das lanes não são a única identificação.

## Acceptance criteria

- [ ] Inventário da instalação e de cada extensão classifica todas as ações nas imagens por origem.
- [ ] Cada linha da matriz recebe evidência funcional e visual antes de ser marcada concluída.
- [ ] Painel e divisórias internas arrastam, respeitam mínimos e restauram tamanho.
- [ ] Menus aparecem em todos os tipos de alvo e operam sobre o repo/revisão corretos.
- [ ] Popover do commit contém dados reais e links interativos sem desaparecer no caminho do cursor.
- [ ] Comparações, HEAD, histórico e patch abrem/produzem o conteúdo da revisão indicada.
- [ ] Worktrees são enumeradas inclusive fora da pasta, sem misturar índice/status/mensagem.
- [ ] Criar/abrir/remover worktree funciona em fixture; repo principal e alterações são protegidos.
- [ ] `cd *front` + Tab preenche a primeira pasta; novos Tabs percorrem a busca original,
      Shift+Tab volta e Enter executa o candidato preenchido. Validado por testes do editor;
      falta a verificação manual no aplicativo instalado.
- [ ] Autocomplete preserva caminho/escape e highlights válidos; zero resultado mantém a entrada.
- [ ] Capturas comparáveis documentam geometria e todos os estados antes de afirmar pixel perfect.
- [ ] Trocar/remover projeto com menu/consulta pendente não causa panic nem mutação em outro repo.

## Implementation checklist

### Frontend
- [x] P0: preencher e alternar caminhos com wildcard, preservando a busca original e o Enter.
- [ ] P1: splitters, scrolls independentes, estado persistido e teclado.
- [ ] P1: menus de arquivo/commit/ref com alvo tipado, submenus e dismiss.
- [ ] P1: popover rico, tooltip, seleção e ações por hover.
- [ ] P2: comparações/histórico/HEAD e worktrees usando fluxos existentes.
- [ ] P2: integração de contexto com agente mediante ação explícita.

### Backend
- [x] P0: wildcard de caminhos no motor e filtragem do menu.
- [x] P0: preservar tipo arquivo/pasta nas sugestões nativas do PowerShell.
- [ ] P2: operações de worktree, commit details, comparações e arquivo em revisão.
- [ ] P2: stash por escopo e exportação de patch; manter limites de operação por repo.

### Data / Contracts
- [ ] Alvos com repo/grupo/revisão; identidade por worktree e geração assíncrona.
- [ ] Preferências de dimensões e detalhes de commit sob demanda.

### Permissions
- [ ] Confirmar escopo de operações destrutivas; separar remover projeto de remover worktree.
- [ ] Validar destino e dirty state novamente no submit.

### Analytics
- [ ] Decidir se há necessidade real de eventos antes de instrumentar.

### Tests
- [ ] P0: regressão red/green de geração, filtro, highlights e resultado de Tab.
- [ ] Testes reais de Git em diretórios temporários para novas operações.
- [ ] Testes de modelo para alvo obsoleto, troca de repo e persistência.
- [ ] Testes GUI de menus/popover/resize e revisão visual das capturas.

## Testing checklist

Evidência da segunda revisão P0 — preenchimento e ciclo no editor:

- Motor: 189 testes aprovados, 7 ignorados preexistentes, usando o registro completo de comandos
  da aplicação para `cd` e `Set-Location`, com/sem alias e com/sem pastas correspondentes.
- Protocolo nativo: 9 testes aprovados, incluindo metadados arquivo/pasta e valores inválidos.
- Editor: 24 aprovados, 1 ignorado preexistente. O cenário novo usa uma ou duas pastas, sugestões
  internas e nativas, uma opção `-db` concorrente, preenchimento inicial, ciclo, Shift+Tab,
  decisão de executar com Enter e invalidação após edição manual.
- Regressões adicionais: 5 de sugestões nativas, 2 de combinação entre fontes e 2 de dispatch.
- Clippy aprovado com `-D warnings`: `warp_completer` e `warp_terminal` com todos os alvos/testes;
  aplicação com `--lib --features gui`. A checagem de todos os testes da aplicação tem o bloqueio
  preexistente em `local_git/operations_tests.rs` pelo uso de `std::process::Command`.
- O bootstrap real do PowerShell retornou as sete pastas `front` no diretório do projeto,
  identificadas como diretórios; intervalo de substituição: início 3, comprimento 6.
- Dentro de `agora-vai-front`, o PowerShell real retorna zero candidatos para a mesma consulta,
  mantendo início 3 e comprimento 6; não retorna opções como `-db` nesse caso.
- Logs: `target/tab-cycle-completer-suite-final.log`, `target/tab-cycle-terminal-suite-final.log`,
  `target/tab-cycle-ui-suite-final.log`, `target/tab-cycle-native-regressions.log`,
  `target/tab-cycle-combined-regressions.log`, `target/tab-cycle-dispatch-regressions.log` e
  `target/tab-cycle-powershell-smoke.json`.
- A checagem final do teste com registro completo também passou em
  `target/tab-cycle-completer-clippy-final.log`.
- Build de distribuição `rlto` com `release_bundle,gui` e `-j 2` aprovada em 64m24s;
  bootstrap atualizado confirmado dentro do executável. Log: `target/tab-cycle-release-build.log`.
- Executável instalado em `D:/Program Files/KikitoTerminal/warp-oss.exe`, SHA256
  `65838B93CEF7A5B957FA5B7944F54BB765C45B92A447EB1D6574FF3BB9D41B08`.
- Backup anterior: `warp-oss.exe.before-tab-cycle-fix-20261126-173610.bak`, na mesma pasta.
  Recibo com hashes: `target/kikito-tab-cycle-update-result.json`.
- Inicialização do executável instalado verificada com `--warpctrl --version`: código de saída 0.
  A validação manual de teclado na interface instalada continua pendente; a sessão aberta deve
  ser reiniciada completamente para carregar a nova versão e o bootstrap do PowerShell.

Evidência da primeira revisão P0 — geração e filtro, sem validação do ciclo no editor:

- PowerShell real: `CommandCompletion::CompleteInput('cd *front', 9, $null)` lista
  `agora-vai-front` e `agora-vai-frontend` em fixture isolada.
- Antes da correção, `wildcard_directory_completion_finds_front_projects` falhou: lista vazia.
- Depois da correção: `cargo test -p warp_completer --features warp_core/test-util --lib
  --target x86_64-pc-windows-msvc`: 188 aprovados, 7 ignorados preexistentes.
- `cargo clippy -p warp_completer --all-targets --tests --features warp_core/test-util
  --target x86_64-pc-windows-msvc -- -D warnings`: aprovado.
- Artefatos: `target/wildcard-completion-red.log`, `target/wildcard-completion-suite.log`,
  `target/wildcard-completion-clippy.log`. A feature `warp_core/test-util` é necessária para
  inicialização das flags nos testes isolados desse crate.
- Os testes novos cobrem geração, filtro, highlights, resultado de Tab, múltiplos candidatos,
  case, espaços, Unicode, diretórios ocultos, distinção arquivo/pasta e ausência de resultados.
- A verificação acima não substitui a validação interativa de Tab/Enter no app instalado.
- Ambiente validado: Windows x64. Linux/macOS não foram executados; `oz-dev` não está disponível
  nesta máquina para descobrir runners remotos. Nenhum commit/push foi feito para habilitar CI.
- Build de distribuição `rlto` concluída. A primeira ligação ThinLTO esgotou memória; a repetição
  com `-j 2` terminou com sucesso, mantendo as otimizações e features de distribuição.
- Executável instalado em `D:/Program Files/KikitoTerminal/warp-oss.exe`, SHA256
  `C18EDE2ABA071C8194CE35B63410C9A0F017D1FCBD5073F8DA82004C9C20FE01`.
- Backup: `D:/Program Files/KikitoTerminal/warp-oss.exe.before-wildcard-completion-fix-20261126-145820.bak`.
- Inicialização do executável instalado com `--warpctrl --version`: código 0. A sessão GUI em
  execução precisa ser encerrada e reaberta para carregar o novo executável.

- [ ] Unit tests: autocomplete e regras de disponibilidade dos menus.
- [ ] Integration tests: Git real, duas worktrees e índices independentes.
- [ ] E2E/smoke: Tab/Enter real no PowerShell e fluxo Git no WarpUI desktop.
- [ ] Validation scenarios: nomes/paths/refs inválidos, upstream ausente, Git antigo.
- [ ] Permission scenarios: acesso negado, credencial indisponível, arquivo readonly.
- [ ] Loading/error/empty states: repo sem commits, consulta cancelada e retry.
- [ ] Edge cases: Unicode, espaços, renames, binários, merges e projeto removido.

## Risks/dependencies

A referência mistura Code-OSS e extensões; sem identificar origem/licença não há promessa de cópia
direta. Pixel perfect depende de capturas equivalentes e inspeção do app real. O motor de terminal
compartilhado também atende outras plataformas; manter testes de caminhos Unix/Windows e planejar
verificação de shells. Esta especificação não autoriza commit, push ou publicação.

## Open Questions

- Qual extensão fornece exatamente as ações de IA do menu de commit capturado?
- Qual fonte/zoom/DPI e dimensões serão fixados para comparação visual final?
- Share deve significar copiar link/patch ou integrar algum serviço específico?

## Assumptions

- A primeira task pede auditoria e plano implementável; a segunda pede correção imediata.
- A experiência desejada é nativa WarpUI, com equivalência visual/funcional à referência.
- `*front` descreve um argumento de caminho, principalmente em `cd`; não é execução de curinga.
- Operações Git e de worktree de validação usam fixtures, nunca os projetos reais do usuário.
