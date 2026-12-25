# ChromeDevTools/chrome-devtools-mcp

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 64697 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | BSD-3-Clause, segundo a API do GitHub · pode adaptar código |
| Stack | TypeScript, Puppeteer, partes do Chrome DevTools |
| Windows | sim: a documentação traz o caminho do perfil no Windows |

## O que é
Servidor MCP do time do Chrome para um agente operar, medir e depurar páginas com o DevTools.

## Como funciona
`src/BrowserManager.ts` abre o Chrome ou se conecta a um. `src/McpContext.ts` guarda as páginas e a seleção; `src/McpPage.ts` guarda o estado de cada uma (leitura, diálogo, emulação). `src/ToolHandler.ts` escolhe a fila, roda a ferramenta e monta a resposta.

## Respostas às perguntas

**Abas por agente.** Não há dono de aba. O isolamento vem de três coisas:
- `pageId` obrigatório em cada ferramenta de página, ligado por padrão;
- `isolatedContext` em `new_page`, que separa cookies;
- `--isolated`, que dá um perfil temporário a cada servidor.

Quem souber o `pageId` pode fechar a página, exceto a última. `--idleTimeout` fecha o navegador que ele abriu ou só desconecta do que já existia; vem desligado.

**Ferramentas:**

| Grupo | Nomes |
|---|---|
| Entrada | click(uid, dblClick, button), click_at(x, y), drag(from_uid, to_uid), fill(uid, value), fill_form(elements), handle_dialog(action, promptText), hover, press_key, type_text(text, submitKey), upload_file(uid, filePaths) |
| Navegação | list_pages, new_page(url, background, isolatedContext), navigate_page(type, url, ignoreCache, initScript, handleBeforeUnload), select_page(pageId, bringToFront), close_page, wait_for(text[], visible) |
| Emulação | emulate, resize_page(width, height) |
| Rede | list_network_requests, get_network_request; com opção, mock_network e remove_network_mock |
| Depuração | take_snapshot(verbose, filePath), take_screenshot, evaluate_script, list/get de console, get_css_styles, set_logpoints, lighthouse_audit, screencast_start/stop, open_devtools, reveal_in_devtools, get_devtools_comments, resolve_devtools_comment |
| Desempenho | performance_start_trace, stop_trace, analyze_insight, analyze_custom_track |
| Por opção | 14 de memória, 5 de extensões, 4 de aplicativo instalável, 2 de WebMCP, 2 de terceiros, 1 de WebAuthn |

**Emulação.** Uma ferramenta só (`src/tools/emulation.ts`): rede (Offline, Slow 3G a Fast 4G), CPU de 1 a 20 vezes, localização, agente do navegador, tema, cores forçadas, contraste, movimento reduzido, cabeçalhos e `viewport` no formato `390x844x3,mobile,touch,landscape`. Não há fuso nem idioma. Persiste porque a conexão continua viva.

**Leitura.** Árvore de acessibilidade com `uid` estável por elemento, iframes incluídos, texto ou arquivo. Não há diferença entre leituras.

**Esperas.** `src/utils/WaitForHelper.ts`: 100 ms para ver se uma navegação começa, até 3 s por ela e até 3 s para o DOM ficar 100 ms parado. Os tempos crescem com a CPU e a rede emuladas.

**Conexão CDP.** `--browserUrl`, `--wsEndpoint` ou `--autoConnect`, que lê o `DevToolsActivePort`. Usa Puppeteer, com `defaultViewport: null`.

**Instruções ao agente.** `skills/chrome-devtools/SKILL.md` ensina a ordem navegar, esperar, ler, agir. `docs/design-principles.md` fixa: erro que ensina a corrigir e arquivo no lugar de dado grande.

## O que aproveitar no Kikito

### Uma ferramenta de emulação completa
- **O que a pessoa ganha:** pedir "celular escuro em 3G" numa chamada, e voltar ao normal em outra.
- **Como fizeram:** cada chamada substitui tudo; campo omitido é limpo. `src/tools/emulation.ts`, aplicado em `src/McpPage.ts`
- **Detalhe que importa:** `Emulation.setEmulatedMedia` também substitui a lista inteira. É preciso guardar o estado e reenviar todos os itens, senão mudar o tema apaga o contraste.

### Emulação que volta depois de outra sessão mexer
- **O que a pessoa ganha:** o tamanho de celular não some depois de uma captura ou auditoria.
- **Como fizeram:** reaplicam o estado guardado (`restoreEmulation`). `src/McpPage.ts`
- **Detalhe que importa:** o Chrome ignora um tamanho igual ao último enviado pela mesma sessão. Eles mandam antes a largura menos 1.

### Id de página que nunca acerta outra
- **O que a pessoa ganha:** um id velho falha em vez de clicar na aba errada.
- **Como fizeram:** contador único do processo, nunca reaproveitado, nem após reconectar. `src/McpContext.ts`
- **Detalhe que importa:** quando a página escolhida some e outra assume, a resposta avisa que houve troca.

### Fila por página
- **O que a pessoa ganha:** dois agentes trabalham ao mesmo tempo sem um esperar o outro.
- **Como fizeram:** cada ferramenta declara `page`, `exclusive` ou `none`; as de página rodam na fila daquela página. `src/ToolHandler.ts`
- **Detalhe que importa:** a ação cancelada mantém a fila presa até terminar de verdade, para não cruzar com a próxima.

### Segundo plano imposto pelo servidor
- **O que a pessoa ganha:** nenhuma aba de agente rouba a tela.
- **Como fizeram:** `--backgroundNewPages` ignora o que o modelo pedir. `src/tools/pages.ts`
- **Detalhe que importa:** a página recebe foco emulado só quando uma ferramenta a usa; listar não altera as abas do usuário.

### Estilo real do elemento
- **O que a pessoa ganha:** o agente descobre qual regra de CSS venceu, sem adivinhar.
- **Como fizeram:** `get_css_styles` devolve valor final, regras e cascata, em páginas. `docs/tool-reference.md`
- **Detalhe que importa:** pedir só as propriedades necessárias mantém a resposta curta.

## Ressalvas
- `resize_page` muda a janela de verdade. No Kikito, o equivalente seguro é a emulação.
- São mais de 60 ferramentas quando tudo está ligado. As categorias por opção existem para conter isso.
- Sem dono de aba, não resolve sozinho a disputa entre agentes.
