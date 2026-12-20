# Checkpoint atual — paridade ainda reprovada

Este registro atualiza os checkpoints históricos de progress.md; o escopo integral permanece pendente de aprovação visual e funcional.

- Referência real: vscode-commit-dropdown.png, vscode-repository-more-actions.png, vscode-repository-commit-submenu.png e vscode-repository-gitlens-submenu.png. Capturas inspecionadas. Dropdown tem quatro ações; More → Commit contém variantes staged/all/amend/signed-off e contribuições GitLens. Submenu GitLens contém Generate Commit Message, Compose Commits e Switch GitLens AI Provider/Model. Nenhuma chamada de IA executada.
- Dropdown e More do candidato usam Menu compartilhado ancorado aos botões, com exclusão mútua. Larguras medidas: 210.421875 e 270.484375; itens 24px/fonte 13px. Branch/stash/tag ainda possuem seletores provisórios, diferentes dos Quick Picks. Botão principal rotulado Commit também no smart commit.
- Diff central readonly registrado como pane efêmero. Apresentação unificada provisória, ainda diferente do lado a lado/multiDiff. CodeManager separa panes por janela, acompanha movimentação e remove pelo pane_id; quatro testes novos aguardam execução. Refresh mantém foco sem puxá-lo de outra pane.
- Leitor corrigido para rename preparado, referências resolvidas, gitlinks, permissões e substituição de symlink por arquivo. Novo caso Windows core.symlinks=false não exige privilégios de symlink; ainda não executado. Regressões de descarte/conflito também aguardam execução.
- Artefatos debug anteriores não existem mais; dependências sendo recompiladas. Check atual sessão88199/cargo34068, target/git-parity-central-diff-check-retry.log, ainda sem resultado final. Houve edições enquanto compilava dependências: repetir o check afetado no candidato final. Resultados antigos não validam as alterações atuais.
- Sem novo render, Clippy, formatter final ou instalação. Pendentes hover rico, ações completas, seletores, cards independentes, worktrees, hierarquia/erros, fluxos e comparação visual. Não há aprovação de paridade.

Próximo passo: continuar a mesma sessão88199, corrigir compilação e executar os testes novos; gerar candidato e comparar interface real, preservando todos os requisitos do usuário.

## Continuação — grupos e mensagem completa

- CopyLocalGitCommitMessage agora lê o corpo completo do commit solicitado por operação Git local, sem usar apenas LocalCommit.subject. Menu de contexto e ação expandida usam a nova leitura; clipboard só é escrito quando a leitura termina com sucesso. Teste com commit histórico de título/corpo/trailer e HEAD distinto adicionado, ainda não executado.
- Grupos Merge Changes, Staged Changes e Changes agora têm estados de recolhimento independentes. Conflitos aparecem no primeiro grupo, não misturados nem contados em Changes. Grupo vazio comum não cria cabeçalho/mensagem extra. Descartar tudo está no cabeçalho, removida linha adicional. Arquivos modificados e novos intercalados por caminho. Tudo ainda aguarda render/validação visual.
- StageLocalGitWorkingTreeGroup prepara somente caminhos não conflitantes obtidos do status, em uma invocação Git com pathspecs literais. Não usa git add . que resolveria conflitos implicitamente. Novo teste staging_working_tree_group_keeps_unmerged_index_entries_unresolved cria índice unmerged real e confere preservação dos estágios, além do preparo de arquivo comum/novo; execução pendente.
- Check88199 continua vivo, em dependências arborium/jaq/zstd; sem resultado final nem aprovação do candidato. Não iniciar compilação duplicada. Alterações durante dependências exigem check final posterior. Paridade integral permanece pendente.
