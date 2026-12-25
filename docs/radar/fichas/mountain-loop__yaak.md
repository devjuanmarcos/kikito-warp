# mountain-loop/yaak

| Campo | Valor |
|---|---|
| Área | api |
| Estrelas | 19680 em 2026-12-24 |
| Último push | 2026-12-23 |
| Licença | MIT · pode adaptar código |
| Stack | Rust, Tauri, React; plugins em TypeScript |
| Windows | sim: o README oferece download para Windows |

## O que é
Cliente leve para REST, GraphQL, WebSocket, SSE e gRPC, com núcleo em crates Rust separados (`crates/yaak-http`, `crates/yaak-grpc`, `crates/yaak-sse`, `crates/yaak-ws`), o que o torna a referência mais próxima do Kikito.

## Como funciona
1. Os campos aceitam funções de modelo, renderizadas na hora do envio (`crates/yaak-templates/src/renderer.rs`, não aberto).
2. Plugins implementam essas funções e os tipos de autenticação (`plugins/`).
3. O envio grava resposta e histórico no banco (`crates/yaak-models/src/queries/http_responses.rs`).

## O que aproveitar no Kikito

### `response.body.path` como valor de campo
- **O que a pessoa ganha:** encadeia requisições escolhendo a origem e o JSONPath, sem script; a dependência é enviada sozinha.
- **Como fizeram:** políticas "quando não houver resposta", "sempre", "quando expirar (TTL)" e "nunca", em `plugins/template-function-response/src/index.ts`.
- **Detalhe que importa:** a pré-visualização nunca reenvia com "sempre"; corpo grande demais gera erro em vez de texto vazio.

### Perguntar um valor na hora do envio
- **O que a pessoa ganha:** código 2FA ou id digitado ao enviar, sem editar ambiente.
- **Como fizeram:** `prompt.text` com memória "nunca", "expira" ou "sempre", por workspace (`plugins/template-function-prompt/src/index.ts`).
- **Detalhe que importa:** para MCP, a chamada precisa falhar com mensagem clara quando não há quem responda (inferência minha).

### OAuth2 pelo navegador
- **O que a pessoa ganha:** pega e renova o token sem copiar e colar.
- **Como fizeram:** código com PKCE, retorno em `http://127.0.0.1:<porta>/callback` ou navegador embutido (`plugins/auth-oauth2/src/grants/authorizationCode.ts`, `plugins/auth-oauth2/src/callbackServer.ts`).
- **Detalhe que importa:** token guardado por hash de contexto, client id, URLs e usuário; se não vier `expires_in`, usa o `exp` do JWT (`plugins/auth-oauth2/src/store.ts`). O Kikito já tem navegador embutido para o fluxo.

### MCP que também cria e edita requisições
- **O que a pessoa ganha:** o agente documenta a API que acabou de escrever, na coleção.
- **Como fizeram:** ferramentas de listar, enviar, enviar pasta, criar, atualizar e apagar em `crates/yaak-mcp/src/server.rs`.
- **Detalhe que importa:** apagar também está exposto; no Kikito, separar leitura de escrita.

### Histórico curto por requisição e copiar como cURL
- **O que a pessoa ganha:** compara com a resposta anterior sem o disco crescer sem limite.
- **Como fizeram:** máximo de 20 respostas por requisição (`crates/yaak-models/src/queries/mod.rs`), apagando corpo junto (`crates/yaak-models/src/queries/http_responses.rs`); cURL gerado da requisição já renderizada (`plugins/action-copy-curl/src/index.ts`).
- **Detalhe que importa:** o cURL sai com segredos em claro.

### Cookie jar
- **O que a pessoa ganha:** sessão por cookie funciona entre requisições.
- **Como fizeram:** correspondência de domínio e caminho da RFC 6265, caminhos mais longos primeiro (`crates/yaak-http/src/cookies.rs`).
- **Detalhe que importa:** é Rust isolado e adaptável sob MIT.

## Ressalvas
- gRPC por reflexão (`crates/yaak-grpc/src/reflection.rs`), SSE (`crates/yaak-sse/src/sse.rs`) e cifragem XChaCha20 (`crates/yaak-crypto/src/encryption.rs`): só vi assinaturas. WebSocket e GraphQL não abertos.
- Não vi testes ou asserções sobre respostas (não confirmado).
- O repositório tem crate de licença (`crates-tauri/yaak-license`); o que é pago não foi conferido.
