# Controles de navegação — validação em andamento

O coordenador oferece `control_project_navigation_as_user` com as ações voltar, avançar,
recarregar e parar. Essa entrada é da GUI: valida o projeto, exige persistência disponível,
assume controle humano e verifica a drenagem antes de enviar o comando ao controlador atual.
Uma página sem controlador não revoga o lease existente. Uma tomada de controle com comandos
já emitidos revoga novas ações do agente, mas preserva os tokens até sua conclusão.

O host rejeita comandos de páginas fechadas e verifica a disponibilidade atual do histórico
antes de voltar ou avançar. Os comandos não inventam uma URL de destino: os eventos nativos
continuam responsáveis pela publicação durável de URL e título. Parar também respeita a
drenagem; não é uma confirmação de que um comando CDP anterior terminou ou foi cancelado.

A admissão atual rejeita controles enquanto outra operação de metadados está pendente.
A fila interativa e a política concorrente completa ainda precisam ser integradas ao produto.
Agentes devem usar a autorização própria do gateway, que permanece pendente.

## Prova preparada

O probe aceita `--navigation-controls` apenas com fixtures HTTP de loopback e sem o modo de
recorte nativo. Antes de informar prontidão, ele exercita voltar, avançar, recarregar e parar
uma navegação ainda em andamento. A fixture lenta mantém a resposta aberta. A prova exige
conclusão interrompida com erro nativo, restaura a URL original e informa a identidade do target.
O smoke confere os relatórios dos dois controladores antes de continuar seus testes existentes.

- O teste de restrição da fixture passou em `target/project-browser-controls-probe-tests.log`.
- A sintaxe do smoke passou na checagem do Node.
- Os testes do coordenador estão em `target/project-browser-controls-app-tests.log`.
- O binário atualizado está aguardando build em `target/project-browser-controls-probe-build.log`.

A prova real, Clippy e a formatação final ainda estão pendentes. Os testes de admissão não
abrem WebView2 e não comprovam os comandos nativos. A pane, popups/OAuth e o gateway continuam
no escopo original de `impl/project-browser.md`.
