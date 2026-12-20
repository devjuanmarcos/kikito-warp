# Operações duráveis da GUI

O modelo prepara seleção, navegação e fechamento com `prepare_user_tab_mutation` e aplica
o resultado com `commit_user_tab_mutation`. O plano contém o snapshot para gravação e a versão
anterior do grupo afetado. A confirmação revalida esse grupo e as permissões sem substituir
o estado volátil dos outros grupos. Remover outro projeto durante a espera não o restaura.

O coordenador Windows expõe `select_project_tab`, `navigate_project_tab` e `close_project_tab`.
A resposta `PendingTabOperation` reserva a identidade da aba; `wait()` confirma a operação.
O coordenador retém a tarefa mesmo se o consumidor abandonar a resposta. Durante a espera,
`is_saving_metadata()` permite apresentar progresso e impede outra gravação pelo coordenador.

| Operação | Controle e publicação |
| --- | --- |
| Selecionar | Preserva o lease existente; altera a seleção depois da confirmação da persistência. |
| Navegar | Valida a URL antes de revogar o lease, assume controle humano e exige drenagem. Salva a intenção antes de enviar ao controlador. |
| Fechar | Assume controle humano, remove os metadados depois da confirmação e mantém os tokens de comandos já emitidos até sua conclusão. |

Falha de gravação preserva os metadados publicados. A tomada de controle humano permanece,
pois restaurar silenciosamente um lease revogado poderia permitir novas ações do agente.
Falha de envio ao motor mantém a URL já salva e retorna erro; isso não confirma carregamento.
Um binding sem controlador é removido para permitir recuperação posterior.

Criações nativas canceladas continuam retidas até seu callback terminar. Enquanto houver essa
criação pendente, não é admitido outro controlador para a mesma aba. Um resultado cancelado
tardio passa pela limpeza normal sem substituir o diagnóstico da operação atual.

## Evidências e limites

- `target/project-browser-mutations-core-tests.log`: 62 testes passaram no código atual.
- `target/project-browser-mutations-core-clippy.log`: Clippy passou com `-D warnings`.
- `target/project-browser-mutations-app-tests.log`: primeira compilação da GUI falhou em cinco
  conversões de erro com referência mutável (`E0631`). As chamadas foram corrigidas.
- `target/project-browser-mutations-app-tests-final.log`: os 16 testes do coordenador passaram;
  compilação de 23m17s, execução de 0,03s.
- `target/project-browser-mutations-app-clippy.log`: Clippy de biblioteca e testes passou com
  `-D warnings` em 8m51s.

Os testes do coordenador usam confirmação de persistência controlada e não abrem WebView2.
Eles não comprovam carregamento, eventos nativos, fechamento físico de controladores ou entrada
na pane real. Os oito arquivos Rust do lote foram formatados por último, depois dos testes e
Clippy, sem nova execução dessas verificações após a formatação.

Essas operações são entradas humanas da GUI. A fila concorrente e os comandos de agentes
precisam de autorização própria no gateway; não devem tomar controle humano por esse caminho.
Continuam pendentes eventos nativos, pane, gateway/CLI/MCP, Settings e os gates da especificação.
