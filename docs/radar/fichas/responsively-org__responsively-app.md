# responsively-org/responsively-app

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 25659 em 2026-12-25 |
| Último push | 2026-12-22 |
| Licença | AGPL-3.0 · só a ideia |
| Stack | TypeScript, Electron, React |
| Windows | sim: o README oferece instalador e Chocolatey |

## O que é
Navegador para desenvolver telas responsivas: a mesma página aparece em vários aparelhos lado a lado, com clique e rolagem espelhados. A versão 2 traz um servidor MCP.

## Como funciona
O MCP roda dentro do aplicativo (`desktop-app/src/main/mcp/index.ts`) e um lançador (`desktop-app/src/mcp-cli/server.ts`) liga o agente a ele. Os comandos chegam à interface por uma ponte (`desktop-app/src/renderer/components/McpBridge/commands.ts`) e agem nas telas abertas.

## Respostas às perguntas

**Abas por agente.** Não existe. Há um conjunto único de telas, dividido entre a pessoa e todos os agentes. O alvo é o aparelho, com o primeiro como padrão.

**Ferramentas** (todas em `desktop-app/src/main/mcp/toolDefs.ts`):

| Nome | Parâmetros |
|---|---|
| get_app_state, list_devices | nenhum |
| navigate | url |
| set_active_devices | devices (ids ou nomes) |
| set_device_options | device, width, height, orientation, colorScheme, reset |
| set_mirroring | enabled, device |
| read_page | device |
| click | selector, device |
| type_text | text, selector, clear, pressEnter, device |
| scroll_to | selector, text ou x/y, exact, block, device |
| screenshot | device, fullPage, originalResolution |

**Emulação.** Pelo MCP: largura e altura de 1 a 10000, orientação e tema por aparelho. O catálogo (`desktop-app/src/common/deviceList.ts`) guarda tamanho, DPR, toque e agente do navegador. O tema usa `Emulation.setEmulatedMedia` numa sessão mantida aberta. Não encontrei rede, CPU, localização, fuso ou idioma no MCP. Vale até fechar o aplicativo.

**Leitura.** Script simples (`desktop-app/src/main/mcp/interactions.ts`): 3 mil caracteres de texto e até 100 elementos com seletor CSS. Sem acessibilidade, refs, iframes ou diferença.

**Esperas.** Carga de até 30 s ao navegar e 500 ms fixos depois de clicar ou digitar. Pop-up abre na própria tela ou fora, conforme a opção; esquema desconhecido é negado (`desktop-app/src/main/popup-policy.ts`).

**Conexão CDP.** Não oferece porta para Playwright no que li; usa o depurador interno do Electron.

**Instruções ao agente.** Cada descrição diz qual ferramenta usar antes e depois.

## O que aproveitar no Kikito

### Várias larguras numa captura só
- **O que a pessoa ganha:** pedir "mostre no celular, no tablet e no notebook" e receber as três imagens juntas.
- **Como fizeram:** uma chamada devolve uma imagem rotulada por aparelho; o que falhou aparece com o motivo. `desktop-app/src/main/mcp/screenshots.ts`
- **Detalhe que importa:** JPEG com no máximo 1000 px de largura por padrão, e PNG original só quando pedido. O rótulo traz nome, tamanho e endereço.

### Ajuste de tela com volta
- **O que a pessoa ganha:** testar 500 px ou modo escuro sem estragar o aparelho salvo.
- **Como fizeram:** opções valem só na sessão; campo omitido não muda e `reset` volta ao original. `desktop-app/src/main/mcp/toolDefs.ts`
- **Detalhe que importa:** a resposta diz se o ajuste já foi aplicado ou se espera a tela reaparecer.

### Sessão de depuração dividida
- **O que a pessoa ganha:** o tema emulado não some quando a captura termina.
- **Como fizeram:** contador de usos: a conexão só fecha quando o último sai, e só se foi aberta por eles. `desktop-app/src/main/debugger-lease.ts`
- **Detalhe que importa:** os pedidos de tema rodam em fila, para o antigo não terminar depois do novo. `desktop-app/src/main/device-color-scheme.ts`

### Página inteira sem mudar o layout
- **O que a pessoa ganha:** captura longa fiel, com `vh` e cabeçalho fixo corretos.
- **Como fizeram:** medem o conteúdo e capturam além da tela, sem redimensionar. `desktop-app/src/main/screenshot/full-page.ts`
- **Detalhe que importa:** uma captura por vez em cada página; páginas diferentes podem ir em paralelo.

### Espelhar com escolha
- **O que a pessoa ganha:** rolar num tamanho e ver os outros acompanharem.
- **Como fizeram:** espelhamento ligado para todos, desligável por aparelho. `desktop-app/src/main/browser-sync-mirroring.ts`
- **Detalhe que importa:** clique espelhado repete a ação de verdade em cada tela. Um envio de formulário aconteceria várias vezes; no Kikito, espelhar só a rolagem.

## Ressalvas
- AGPL: não copiar código, nem o catálogo de aparelhos. Refazer a partir da ideia.
- Leitura e clique são mais simples que os atuais do Kikito.
- Cada aparelho é uma página viva; três telas custam memória de três abas.
