# jesseduffield/lazygit

| Campo | Valor |
|---|---|
| Área | git |
| Estrelas | 84678 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | Go, interface de terminal |
| Windows | sim: o README instala por Scoop, Chocolatey e Winget |

## O que é
Interface de terminal para o Git, para quem quer operações avançadas (desfazer, rebase, patch por linha) sem decorar comandos.

## Como funciona
Executa o `git` do sistema e lê o resultado. Desfazer lê o reflog (`pkg/gui/controllers/undo_controller.go`); escolher linhas reescreve o patch (`pkg/commands/patch/transform.go`); os PRs vêm por GraphQL (`pkg/commands/git_commands/github.go`).

## O que aproveitar no Kikito

### Desfazer e refazer pelo reflog
- **O que a pessoa ganha:** um botão que volta commit, merge, reset, rebase ou troca de ramo, inclusive os feitos por um agente no terminal.
- **Como fizeram:** percorrem o reflog de cima para baixo; cada entrada é classificada por regex e desfeita com o inverso. Commit vira reset soft, merge/reset/rebase vira reset hard com stash automático, checkout volta ao ramo. As ações próprias entram marcadas por `GIT_REFLOG_ACTION`, e um contador pula o que já foi desfeito. Não há banco próprio. `pkg/gui/controllers/undo_controller.go`
- **Detalhe que importa:** não cobre arquivos de trabalho, stash, criação de ramo nem push (`docs/Undoing.md`); com merge ou rebase em andamento, recusa. Sempre confirma antes mostrando o hash de destino.

### Linhas escolhidas para o commit
- **O que a pessoa ganha:** marcar linhas soltas e enviar só elas.
- **Como fizeram:** montam um patch parcial: linha não marcada do lado antigo vira contexto, a do lado novo é removida (o contrário quando o patch será aplicado ao avesso), e os cabeçalhos `@@` são recalculados. `pkg/commands/patch/transform.go`, aplicado em `pkg/commands/git_commands/patch.go`
- **Detalhe que importa:** casos que quebram implementação ingênua estão tratados: "sem nova linha no fim do arquivo", arquivo novo, renomeado, e a ordem entre adições e contexto no mesmo bloco.

### Tirar um pedaço de um commit antigo
- **O que a pessoa ganha:** mover ou remover linhas de um commit já feito (útil quando o agente misturou assuntos).
- **Como fizeram:** "custom patch": escolhe linhas no diff do commit e um rebase interativo apaga, move para outro commit, devolve ao índice ou cria um commit novo. `pkg/commands/patch/patch_builder.go`, `pkg/commands/git_commands/patch.go`
- **Detalhe que importa:** reaproveitam o mesmo transformador de patch da etapa de commit.

### De onde veio cada lado do conflito
- **O que a pessoa ganha:** ao resolver, ver qual commit mudou aquelas linhas em cada lado, e não só "ours/theirs".
- **Como fizeram:** `pkg/gui/controllers/helpers/conflict_origin_helper.go` usa as versões do índice (stages) e os commits de cada lado, com caso separado para merge, rebase, cherry-pick e revert, e para trecho apagado.
- **Detalhe que importa:** em rebase os lados se invertem em relação ao que a pessoa espera; mostrar o commit resolve a confusão.

### PR e resultado do CI em uma consulta só
- **O que a pessoa ganha:** ao lado de cada ramo, número do PR, rascunho ou não, e se o CI passou.
- **Como fizeram:** uma única consulta GraphQL com uma subconsulta por ramo, pedindo `statusCheckRollup`; o último resultado fica em disco (`pkg/config/github_pull_request_cache.go`). `pkg/commands/git_commands/github.go`
- **Detalhe que importa:** o token vem de `gh auth token --hostname`, que segue a conta ativa. No Kikito é obrigatório acrescentar `--user` conforme a pasta, ou a conta errada é usada. Filtram também pelo dono do repositório de origem, porque forks repetem nome de ramo.

## Ressalvas
Só interface de terminal: o que se aproveita é a lógica. Não abri o carregador de worktrees nem o controlador de staging (não confirmado).
