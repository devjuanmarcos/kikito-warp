# Verificação de saída do runtime — 2026-12-01

O smoke de persistência agora captura um handle do processo WebView2 informado pelo probe antes
de pedir o fechamento da janela. Aguarda a saída desse processo, com limite de 30 segundos, além
de verificar saída zero do host e indisponibilidade do endpoint CDP. O handle identifica a execução
observada mesmo se o Windows reutilizar o PID. Nenhum processo é morto por essa nova espera.

Cada fechamento grava `<fase>-runtime-exit.json` com PID, confirmação de saída e tempo de espera.
Falha em obter o processo, fechar a janela ou observar a saída reprova o teste. A espera antecede
a próxima execução que usa o mesmo perfil sintético.

## Evidência

- `node script/project-browser/smoke.mjs`: passou, `run-XqEaEm`.
- `node script/project-browser/smoke.mjs --composed`: passou, `run-jg4kL4`.
- Nos dois casos, os cenários existentes verificam compartilhamento de cookie/localStorage,
  persistência após reinício, navegação independente e identidade dos alvos CDP.
- No modo de janela, as três saídas do runtime foram observadas em 1552, 330 e 412 ms.
  Esses números são amostras, não um benchmark.
- Controle negativo em cópia temporária: inverter a asserção `runtimeExit.exited` produziu
  `ERR_ASSERTION` em `stopProbe`. Log: `target/project-browser-runtime-exit-negative.log`.
  A cópia temporária foi removida.
- `node --check script/project-browser/smoke.mjs`: passou.

## Limites

O host nativo agora oferece `BrowserPage::observe_browser_exit`, registrado antes de fechar o
último controlador. O observador filtra o PID, diferencia saída normal de falha e remove seu
handler ao ser descartado. No probe, o fechamento cancela a destruição imediata da janela,
fecha os controladores e mantém a GUI ativa até receber `BrowserProcessExited` normal.
O smoke exige a confirmação de liberação de recursos antes da saída do host.

Validação dessa segunda etapa: smoke janela `run-g7QfML`, composição `run-6VcuCh`, prova sem porta
`9c71e88d9b0e4d2590afef47c4bbfdfe`; todos passaram. Os 13 testes de host/input passaram e Clippy
de biblioteca, testes e exemplo passou. Logs em `target/project-browser-exit-observer-*.log`.

A integração com o encerramento do aplicativo completo continua pendente: ela deve também
cancelar criações em andamento, revogar concessões e drenar comandos. O probe já pronto não
exercita fechamento durante inicialização, crash do renderer ou callbacks que nunca concluem.

A perda anterior e intermitente de localStorage continua sem causa confirmada. Cinco repetições
anteriores também passaram, portanto novos resultados verdes não são prova de correção. O perfil
usado aqui é isolado e contém apenas dados sintéticos; logins Google/Facebook reais continuam sendo
um gate separado. Nenhuma instalação do Kikito ou do Opera foi alterada.
