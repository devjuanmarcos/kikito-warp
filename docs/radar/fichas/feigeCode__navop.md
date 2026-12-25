# feigeCode/navop

| Campo | Valor |
|---|---|
| Área | projeto |
| Estrelas | 2478 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | Apache-2.0 mais licença própria que proíbe produto concorrente (`NAVOP_LICENSE`) · só a ideia |
| Stack | Rust, GPUI |
| Windows | sim: o README lista MSI, EXE e portátil; há `crates/windows_rdp_host` |

## O que é
Área de trabalho nativa com bancos, SSH/SFTP, terminais, desktop remoto, agentes por ACP e um MCP público.

## Como funciona
Um cargo workspace dividido em domínios. Cada domínio implementa um contrato (registrar, iniciar, atalhos, encerrar) e o produto escolhe quais montar, gerando três edições do mesmo código (`crates/domain_api/src/domain.rs`). Conexões guardadas em armazenamento local com cofre de credenciais (`crates/core/src/storage/models.rs`, `crates/core/src/storage/credential_vault/resolver.rs`). Agentes entram por ACP com comandos predefinidos (`crates/ai_chat_view/src/acp/presets.rs`).

## O que aproveitar no Kikito

### Aprovação de ações do MCP dentro do app
- **O que a pessoa ganha:** agentes usam o terminal, mas escrever ou executar pede um clique; ler é livre.
- **Como fizeram:** três modos (negar, perguntar, permitir) por tipo de operação (`crates/public_mcp/src/permissions.rs`); fila de pedidos com um visível e contagem dos demais, limite de 64 (`crates/mcp_approval/src/queue.rs`); sem tratador, nega; há motivo próprio para tempo esgotado (`crates/public_mcp/src/approval.rs`).
- **Detalhe que importa:** a autorização vale uma vez, expira e fica presa aos argumentos exatos; chaves com "password", "token" ou "secret" são ocultadas no pedido (`crates/public_mcp/src/approval_grants.rs`). Ferramentas carregam nível de risco (`crates/tool_runtime/src/descriptor.rs`).

### Credencial separada da conexão
- **O que a pessoa ganha:** cadastrar a chave uma vez e reutilizar em bancos, SSH e proxy.
- **Como fizeram:** a conexão guarda uma referência; a resolução cria uma cópia só em memória, que nunca é gravada. `crates/core/src/storage/credential_vault/resolver.rs`
- **Detalhe que importa:** vale para `.kikito/api`, que vai para o Git.

### Marcar conexão de produção
- **O que a pessoa ganha:** não confundir o banco de desenvolvimento com o de produção.
- **Como fizeram:** ambiente por conexão (não informado, desenvolvimento, homologação, produção), com apelidos como `prod` e `dev`. `crates/core/src/storage/models.rs`
- **Detalhe que importa:** não confirmei quais travas a tela aplica quando é produção (não confirmado).

### MCP de desenvolvimento não pode tomar o lugar do instalado
- **O que a pessoa ganha:** agentes continuam falando com o app certo.
- **Como fizeram:** arquivo de descoberta com pid, porta e token, separado por modo (instalado, desenvolvimento, portátil). O comentário relata um incidente em que a versão de desenvolvimento sequestrou os clientes. `crates/public_mcp/src/discovery.rs`
- **Detalhe que importa:** conferir o mesmo no canal de controle do Kikito.

## Ressalvas
Licença impede aproveitar código. Projeto de um autor, criado em 2026-07, com patrocínio de revendedor de API no README. Não abri as telas de banco nem o SSH. `.github/ai` é dirigido a agentes e não foi seguido.
