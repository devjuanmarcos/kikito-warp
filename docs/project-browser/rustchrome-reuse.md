# Reaproveitamento do RustChrome

Auditoria de código em 2026-12-01, revisão
`7609154ac78846abf0838f3a6ac215c43f4c7332` do
[RustChrome](https://github.com/RustChrome/RustChrome).
A auditoria inicial não incorporou código externo nem executou o aplicativo. Após autorização
explícita do usuário, o repositório foi clonado em `target/upstream/RustChrome`, na mesma revisão,
e começou a adaptação descrita abaixo.

## Adaptações iniciadas

- `crates/project_browser/src/omnibox.rs` adapta a tabela de buscadores, codificação de consulta
  e resolução de endereço/busca do núcleo upstream. Entrada vazia não navega; localhost e loopback
  implícitos usam HTTP; esquemas explícitos válidos são preservados; a política de navegação
  existente continua valendo. O módulo será consumido pela futura barra WarpUI.
- A licença MIT foi preservada em `third_party/RustChrome/LICENSE`, com origem e revisão em
  `third_party/RustChrome/REUSE.md`. O clone não é uma dependência de execução.
- Downloads, favoritos e controles visuais continuam pendentes de adaptação.

Validação: 49 testes do modelo passaram, incluindo os novos casos de endereço/busca e uma
propriedade de compatibilidade com a política de navegação (64 casos). Clippy de todos os alvos
do modelo passou. Isso não comprova a integração visual da barra, ainda não implementada.

## Decisão

Adaptar componentes pequenos e usar a interface como referência. Manter o modelo de projetos,
propriedade de abas por terminal, persistência e controle de automação do Kikito. O aplicativo
completo não resolve essa distribuição e suas políticas de armazenamento conflitam com o produto.

## Componentes aproveitáveis

| Origem | Aproveitamento | Adaptação necessária |
| --- | --- | --- |
| `crates/rc-core/src/lib.rs`: `normalize`, `search_url`, `encode_query` | Barra de endereço com busca e reconhecimento de URL | Tratar localhost de desenvolvimento com HTTP; manter a política de esquemas do Kikito; não enviar entrada vazia ao sistema operacional. |
| `crates/rc-windows/src/app.rs`: eventos de navegação | Atualizar título, URL, voltar/avançar, carregamento e erro | Encaminhar pelo modelo de abas e identidade de runtime existentes; remover callbacks quando o controlador for retirado. |
| `crates/rc-windows/src/downloads.rs` e `App::on_download` | Nome sugerido, progresso, estado e abertura da pasta | Associar projeto/terminal; usar pasta conhecida do Windows; reservar nomes sem corrida entre downloads concorrentes. O teste de existência de `unique_path` não é reserva atômica. |
| `crates/rc-core/src/features.rs` | Importação/exportação de favoritos, busca de abas e reabertura | Persistir favoritos globalmente e abas fechadas por projeto; preservar as regras de acesso dos agentes. |
| `crates/rc-windows/assets/chrome.html` e `chrome.rs` | Referência de abas, barra de endereço, menus e painéis | Recriar controles em WarpUI com os tokens do Kikito. A interface Windows do RustChrome é HTML em um WebView2 adicional, não componentes Rust de UI diretamente encaixáveis. |

A integração de eventos WebView2 é uma referência útil, mas não substitui a integração de composição,
foco e ciclo de vida já existente no Kikito. O mecanismo de temas também deve alimentar a aparência
do Kikito, sem criar um segundo sistema independente de configurações.

## Comportamentos que precisam ser substituídos

- `Prefs::keep_session` começa falso; a criação de abas usa modo privado quando essa preferência
  está desativada.
- No Windows, `WM_CLOSE` chama `run_shutdown`, que tenta `ClearBrowsingDataAll` sem condicionar
  essa chamada a `keep_session`. Depois limpa a lista persistida de abas. Portanto, mudar apenas
  o padrão da preferência não implementa nossos logins persistentes.
- A sessão persistida é uma lista global de URLs e índice ativo. Não representa projetos,
  organizações, terminais ou concessões de controle concorrente.
- `NewWindowRequested` marca o evento como tratado e abre outra aba pela URL. Isso não demonstra
  preservação de `window.opener` e comunicação de popups necessária para alguns fluxos OAuth.
  Precisamos implementar e validar o fluxo nativo apropriado.
- As políticas de privacidade e permissões não devem ser transportadas integralmente: bloqueios
  de APIs e permissões podem interferir nos sites e testes que o usuário precisa desenvolver.
- Os fallbacks de diretório relativo e carregamento de configuração inválida como padrão não
  substituem nossos caminhos absolutos e restauração que preserva dados corrompidos para análise.
- Não adotar a inicialização com espera e bombeamento síncrono de mensagens em lugar das tarefas
  assíncronas já mantidas pelo host do Kikito.

## Ordem de integração proposta

1. Concluir os pontos pendentes de foco, encerramento e persistência do host existente.
2. Adaptar normalização da barra e eventos de navegação para os controles WarpUI.
3. Adaptar downloads com identificação de projeto/terminal e tratamento de concorrência.
4. Incorporar favoritos e reabertura sem alterar o armazenamento global de cookies e dados dos sites.
5. Validar OAuth e automação simultânea por terminal. RustChrome não dispensa nosso gateway CDP
   com seleção e restrição de alvos por sessão.

## Licença e evidência

A licença MIT permite adaptação, com preservação do aviso de copyright e da licença nas cópias
ou porções substanciais. Qualquer importação futura deve registrar arquivos e revisão de origem.

Os arquivos analisados e o manifesto de URLs/revisão estão no cache local
`target/project-browser-rustchrome-audit/`. A auditoria é estática: não certifica qualidade visual,
consumo de memória, compatibilidade OAuth ou comportamento em execução do RustChrome.

Fontes primárias na revisão fixada:

- [Interface Windows](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/crates/rc-windows/src/chrome.rs)
- [Eventos, downloads e encerramento](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/crates/rc-windows/src/app.rs)
- [Normalização e busca](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/crates/rc-core/src/lib.rs)
- [Favoritos e sessões](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/crates/rc-core/src/features.rs)
- [Licença](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/LICENSE)
