# usebruno/bruno

| Campo | Valor |
|---|---|
| Área | api |
| Estrelas | 48999 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | JavaScript e TypeScript, Electron, React |
| Windows | sim: o readme instala por winget, Chocolatey e Scoop |

## O que é
Cliente de API com coleções em arquivos dentro do projeto, scripts, testes e um CLI para rodar tudo em CI.

## Como funciona
1. A requisição é interpolada e enviada (`packages/bruno-electron/src/ipc/network/index.js`, não aberto).
2. Variáveis pós-resposta e asserções são avaliadas em sandbox (`packages/bruno-js/src/runtime/vars-runtime.js`, `packages/bruno-js/src/runtime/assert-runtime.js`).
3. O CLI percorre a pasta e gera relatório (`packages/bruno-cli/src/commands/run.js`).

## O que aproveitar no Kikito

### Encadear respostas sem escrever script
- **O que a pessoa ganha:** login guarda o token e as próximas requisições usam.
- **Como fizeram:** tabela "variável = expressão sobre `res`", avaliada depois da resposta; erro em uma não derruba as outras (`packages/bruno-js/src/runtime/vars-runtime.js`).
- **Detalhe que importa:** a expressão roda em sandbox QuickJS por padrão.

### Asserções declarativas
- **O que a pessoa ganha:** testa status e campos sem JavaScript; um agente também escreve isso com facilidade.
- **Como fizeram:** linhas "expressão, operador, valor" (`eq` é o padrão), com operadores unários e JSON Schema (`packages/bruno-js/src/runtime/assert-runtime.js`).
- **Detalhe que importa:** o JSON Schema aceita só draft-07 e o erro diz como corrigir.

### Executar a coleção inteira
- **O que a pessoa ganha:** um comando ou botão que roda a pasta em ordem e diz o que quebrou.
- **Como fizeram:** `--bail`, `--delay`, `--env`, `--env-var`, tags e relatórios JSON, JUnit e HTML; script pode pular para outra requisição ou parar (`packages/bruno-cli/src/commands/run.js`).
- **Detalhe que importa:** limite de 10000 saltos contra laço; as não executadas entram como "skipped" com o motivo.

### Segredos fora da coleção
- **O que a pessoa ganha:** versiona `.kikito/api` sem vazar token.
- **Como fizeram:** o arquivo guarda só o nome; o valor cifrado fica em armazenamento do app, por caminho da coleção e ambiente (`packages/bruno-electron/src/store/env-secrets.js`, `packages/bruno-electron/src/utils/encryption.js`, com `safeStorage` do Electron).
- **Detalhe que importa:** quando um script grava um segredo, o valor é esvaziado antes de ir ao disco (`packages/bruno-cli/src/utils/persist-variables.js`).

### Relatório sem dados sensíveis
- **O que a pessoa ganha:** compartilha o resultado sem cabeçalhos ou corpos.
- **Como fizeram:** opções para omitir cabeçalhos e corpos em `packages/bruno-cli/src/utils/sanitize-results.js`.
- **Detalhe que importa:** a remoção de cabeçalho ignora maiúsculas.

## Ressalvas
- WebSocket, gRPC e OAuth2 existem em `packages/bruno-electron/src/ipc/network/` (arquivos não abertos).
- Iteração por CSV ou JSON, geração de código, cookies e histórico não confirmados no código.
- O README menciona edições pagas (não conferi o que fica de fora).
