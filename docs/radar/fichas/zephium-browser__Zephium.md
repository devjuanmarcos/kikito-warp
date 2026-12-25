# zephium-browser/Zephium

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 1428 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | MPL-2.0 (por arquivo) · pode adaptar código, mantendo aberto o arquivo adaptado |
| Stack | Rust, Tauri e `wry` modificados em `vendor/`, Svelte; WebView2 no Windows |
| Windows | sim: há um motor próprio em `crates/zephium-engine/src/platform/windows/` |

## O que é
Navegador de mesa em Rust sobre WebView2, com agentes próprios que trabalham em páginas ocultas. É o caso mais parecido com o Kikito: mesma linguagem, mesmo motor e o mesmo problema de não atrapalhar quem usa a máquina.

## Como funciona
1. Cada página de agente é um controlador WebView2 oculto, preso à janela principal e criado em `about:blank` (`crates/zephium-engine/src/platform/windows/agent_context.rs`).
2. O ambiente é o mesmo das páginas da pessoa, mas o perfil é outro: `agent-<perfil>`, `work-<id>` ou `work-site-<hash do site>`. A opção efêmera usa o modo privado.
3. Enquanto há trabalho, o controlador fica visível para o motor e a janela dele fica recortada para nada (`work_presentation.rs`, na mesma pasta).
4. Sem trabalho, baixa a meta de memória, oculta e pede suspensão.
5. Páginas da pessoa seguem regra própria de sono e descarte (`crates/zephium-engine/src/host/discard.rs`).

O agente não recebe CDP, seletor nem JavaScript livre: só receitas fixas (`docs/agentic-browsing.md`). O MCP do projeto (`crates/zephium-mcp/src/lib.rs`) serve para consumir servidores de terceiros. Não encontrei porta para um agente de fora comandar o navegador.

## O que aproveitar no Kikito

### Perfil por agente no mesmo processo
- **O que a pessoa ganha:** dois agentes entram com contas diferentes no mesmo site, e nenhum mexe na sessão dela.
- **Como fizeram:** `with_profile_name` sobre o ambiente já aberto, em `crates/zephium-engine/src/platform/windows/agent_context.rs`. No `wry` isso vira `SetProfileName` nas opções do controlador.
- **Detalhe que importa:** o nome tem limite de 64 caracteres. O Kikito usa controlador de composição: a chamada equivalente é `CreateCoreWebView2CompositionControllerWithOptions`, que consta da especificação de vários perfis da Microsoft. Falta testar extensões e a lista de alvos do CDP com perfis misturados (não confirmado).

### Levar o login sem levar o perfil
- **O que a pessoa ganha:** o agente isolado já começa logado no site do trabalho.
- **Como fizeram:** cópia limitada de cookies, só das origens pedidas, com conferência antes de escrever e desfazimento em falha. `crates/zephium-engine/src/platform/windows/cookie_transfer.rs`
- **Detalhe que importa:** a documentação proíbe clonar a pasta do perfil ou ampliar a cópia para outros sites. No Kikito, deve ser um pedido explícito da pessoa.

### Baixar a memória antes de suspender
- **O que a pessoa ganha:** mais abas de agente abertas com a mesma memória.
- **Como fizeram:** meta `Low`, `SetIsVisible(false)` e só então `TrySuspend`; na volta, meta `Normal`, `Resume` e visível. `crates/zephium-engine/src/platform/windows/agent_context.rs`
- **Detalhe que importa:** o Kikito já suspende, mas não achei `SetMemoryUsageTargetLevel` no código. É a mudança mais barata da lista. A meta baixa precisa ser desfeita ao mostrar a aba.

### Suspensão que pode ser recusada
- **O que a pessoa ganha:** a aba não fica acordada para sempre porque uma tentativa falhou.
- **Como fizeram:** no máximo 8 suspensões ao mesmo tempo e uma nova tentativa após 30 s. `crates/zephium-engine/src/host/discard.rs`
- **Detalhe que importa:** `TrySuspend` não tem cancelamento. Se o agente voltar durante o pedido, a resposta atrasada precisa retomar a página. O Kikito já cobre esse caso ao mostrar a página.

### Escolher a aba a dormir pelo peso real
- **O que a pessoa ganha:** dorme a aba que gasta 1 GB, não a leve que ficou mais tempo oculta.
- **Como fizeram:** `GetProcessExtendedInfos` liga cada processo às suas páginas; a memória privada vem do Windows. `crates/zephium-engine/src/platform/windows/page_memory.rs`
- **Detalhe que importa:** consultar enquanto o processo da GPU reinicia pode derrubar o navegador; eles esperam até 10 s. O iterador de quadros também exige manter a coleção viva.

### Não descartar o que não dá para recarregar
- **O que a pessoa ganha:** formulário enviado ou preenchido não some.
- **Como fizeram:** o descarte pergunta à página se é seguro e recusa após 2 s sem resposta; também confere áudio e navegação. `crates/zephium-engine/src/host/discard.rs`
- **Detalhe que importa:** a verificação de página aberta por POST aparece no código, mas parte dela só vale no macOS.

## Ressalvas
- `docs/agent-handoff-windows.md` traz comandos dirigidos a agentes. Foi tratado como dado e nada foi executado.
- O módulo `crates/zephium-engine/src/platform/windows/cdp.rs` se declara uma prova ainda não liberada; não usar como modelo pronto.
- A janela recortada resolve o controlador comum, com janela própria. O Kikito já faz o equivalente na composição (`run_off_screen`): não vale trocar.
- Os argumentos do navegador são só `--disable-features=msWebOOUI,msPdfOOUI` e o proxy (`crates/zephium-engine/src/network.rs`). Não há opção contra oclusão.
- Não medi memória nem velocidade; nada foi compilado.
