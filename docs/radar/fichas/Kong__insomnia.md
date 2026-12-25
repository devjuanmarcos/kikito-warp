# Kong/insomnia

| Campo | Valor |
|---|---|
| Área | api |
| Estrelas | 40233 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | TypeScript, Electron, React |
| Windows | sim: o README oferece Windows e há `packages/insomnia/scripts/nsisInstall.nsh` |

## O que é
Cliente para REST, GraphQL, WebSocket, SSE, gRPC e MCP, com scripts compatíveis com Postman, runner de coleção e armazenamento local, Git ou nuvem.

## Como funciona
1. Modelos como a tag `response` são resolvidos no envio (`packages/insomnia/src/common/templating/local-template-tags.ts`).
2. Scripts usam um objeto no estilo Postman (`packages/insomnia-scripting-environment/src/objects/`).
3. O runner executa a seleção e mostra o progresso ao vivo (rota `packages/insomnia/src/routes/organization.$organizationId.project.$projectId.workspace.$workspaceId.debug.runner.tsx`).

## O que aproveitar no Kikito

### Segredo mascarado por padrão
- **O que a pessoa ganha:** token não aparece em prévia, cURL gerado ou log, só no envio.
- **Como fizeram:** cada renderização declara o propósito; só `send` e `script` revelam, o resto mascara (`packages/insomnia/src/common/templating/confidential-value-policy.ts`).
- **Detalhe que importa:** falha fechada. No Kikito vale para as respostas das ferramentas MCP: o agente envia a requisição sem ler o segredo.

### Reenvio da dependência ciente do ambiente
- **O que a pessoa ganha:** trocar de ambiente não reaproveita token do anterior.
- **Como fizeram:** `no-history` e `when-expired` reenviam se o ambiente mudou; há proteção contra recursão por cadeia de requisições (`packages/insomnia/src/common/templating/local-template-tags.ts`).
- **Detalhe que importa:** só reenvia quando o propósito é `send`, nunca na prévia.

### Runner com iterações, atraso, dados e parar na falha
- **O que a pessoa ganha:** roda a coleção várias vezes com uma linha de dados por vez.
- **Como fizeram:** iterações, `delay`, `bail`, `keepLog` e upload de dados na rota do runner; cada item ao vivo tem estado, código, tempo, tamanho e testes (`packages/insomnia/src/common/runner-feedback.ts`).
- **Detalhe que importa:** `bail` vem ligado por padrão.

### Controle de fluxo nos scripts
- **O que a pessoa ganha:** pular uma requisição ou escolher a próxima; coleções do Postman continuam valendo.
- **Como fizeram:** `skipRequest` e `setNextRequest` em `packages/insomnia-scripting-environment/src/objects/execution.ts`.
- **Detalhe que importa:** como o Kikito importa Postman, manter esses nomes evita reescrita.

### Gerar código em várias linguagens
- **O que a pessoa ganha:** copia a requisição como cURL ou trecho de cliente.
- **Como fizeram:** usa HTTPSnippet e lembra alvo e cliente escolhidos (`packages/insomnia/src/ui/components/modals/generate-code-modal.tsx`).
- **Detalhe que importa:** padrão é shell com curl; uma geração lenta não pode sobrescrever a seguinte.

## Ressalvas
- OAuth2 com PKCE e renovação em `packages/insomnia/src/main/network/o-auth-2/get-token.ts` (vi trechos).
- Cookies, gRPC, WebSocket, mock e sincronização em nuvem não foram abertos.
- Há recursos ligados a conta e plano da Kong (não conferi quais).
