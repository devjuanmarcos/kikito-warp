# Eventos de navegação — integração em andamento

`BrowserPage::observe_navigation` registra os callbacks de URL, título, histórico e início/fim
de navegação do WebView2. O observador mantém o último estado e uma sinalização limitada, em vez
de acumular todos os eventos. Seu descarte remove os registros nativos. O padrão de registro foi
adaptado do RustChrome, com atribuição em `third_party/RustChrome/REUSE.md`.

Cada estado inclui URL, título, disponibilidade de voltar/avançar e o resultado conhecido da
navegação. A ausência de resultado significa que o observador ainda não recebeu esse evento;
não significa que a página terminou de carregar. Uma conclusão com ID diferente da navegação
atual é ignorada.

O coordenador inicia uma tarefa por binding depois da criação aceita da página. A tarefa recebe
os estados na thread da GUI e revalida projeto e geração antes de publicá-los. Substituição do
binding, fechamento e exclusão do projeto removem a tarefa e seu estado transitório.

A fila de documentos mantém uma atualização por binding e uma ordem de atendimento. Uma
operação pendente de seleção, navegação, criação ou fechamento retém essas atualizações; depois
da confirmação, a fila prepara o documento sobre os metadados atuais. `PreparedDocumentUpdate`
revalida o vínculo nativo e o grupo antes da publicação, preservando leases e comandos em voo.
Falha de gravação fica disponível em `native_document_error`; `retry_native_document` solicita
nova tentativa explícita, sem um ciclo automático de repetição de uma gravação que falhou.

Na navegação humana, o coordenador descarta o observador e os documentos antigos e instala um
observador antes do envio ao motor por `navigate_observed`. Sua revisão de documento permanece
zero durante os eventos iniciais de carregamento/título e só passa a permitir persistência
quando chega `SourceChanged`. Atualizações de carregamento e histórico sem mudança do documento
não solicitam outra gravação. O estado para apresentação é publicado antes da confirmação; os
metadados canônicos de URL/título só mudam depois dela.

O snapshot inicial `about:blank`, sem um evento de mudança de origem, não substitui uma URL
solicitada diferente. A revisão de origem distingue esse placeholder de uma navegação real
para uma página em branco. A mesma proteção vale para a tentativa explícita de gravação.

## Validação atual

- Três testes do estado de conclusão e da revisão de documento passaram em
  `target/project-browser-native-events-tests-final.log`.
- Os 67 testes do núcleo e Clippy passaram em `target/project-browser-document-tests.log`
  e `target/project-browser-document-clippy.log`.
- `target/project-browser-native-events-app-tests.log` é uma compilação intermediária, iniciada
  antes da integração de persistência e da revisão de documento.
- Os 22 testes atualizados do coordenador passaram em
  `target/project-browser-native-documents-app-tests.log`, incluindo confirmação de gravação,
  falha de disco, nova tentativa, coalescência e proteção do placeholder inicial.
- Clippy do host, testes e probe passou com `-D warnings` em
  `target/project-browser-native-events-host-clippy.log`.
- Clippy de biblioteca e testes do aplicativo passou com `-D warnings` em
  `target/project-browser-native-documents-app-clippy.log`.
- Os onze arquivos Rust alterados e `script/project-browser/smoke.mjs` foram formatados por
  último; não foram repetidos testes ou lint depois da formatação.
- O build do probe passou em `target/project-browser-native-events-probe-build.log`.
- A sintaxe de `script/project-browser/smoke.mjs` passou na checagem do Node.
- O scanner E2E ficou incompleto (exit 2), antes de executar os tiers, por não localizar um
  diretório temporário confiável no ambiente Git Bash/Python Windows. Os caminhos explícitos
  de `rg` e Python foram fornecidos; a restrição de temporários permaneceu. Evidência:
  `target/project-browser-native-events-e2e-review-host.log`. Não há resultado limpo do scanner.

O probe aceita `--navigation-events` para registrar estados de páginas sintéticas. O smoke foi
ampliado para verificar redirecionamento, título dinâmico, histórico de navegação normal e no
mesmo documento, conclusão e identidade do target. Essa prova passou no modo composto em
`target/project-browser-evidence/run-fNqEXL`, com 25 estados nativos registrados na primeira
abertura. Os logs identificam dois targets distintos e confirmam revisão de origem e documento
nos estados finais. O perfil sintético também sobreviveu ao encerramento e à reabertura do host.
O resultado e os logs estão nessa pasta e em `target/project-browser-native-events-smoke.log`.

A gravação durável passou nos testes do coordenador com confirmação de persistência controlada.
O smoke exercita o host diretamente; não comprova o percurso completo entre WebView2,
coordenador e SQLite na pane real. A validação foi local no Windows; não houve execução cloud.
A pane, o gateway CDP e os gates físicos/OAuth/DPI/acessibilidade continuam pendentes.
