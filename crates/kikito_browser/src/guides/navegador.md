# Navegador do Kikito

É o navegador do projeto, o mesmo que o usuário vê. As abas que você abre ficam no grupo do seu terminal e em segundo plano: carregam, rodam e saem na captura sem mudar a tela dele.

## Passo a passo

1. `browser_open({"url":"localhost:3000"})` abre uma aba nova. Ela vira a página atual das próximas chamadas.
2. `browser_read()` devolve o texto e os elementos numerados (`ref`).
3. Aja pelo número: `browser_click({"ref":4})`, `browser_type({"ref":2,"text":"Ana"})`.
4. `browser_wait({"text":"Salvo"})` espera o resultado aparecer.
5. Leia de novo. Os números valem até a próxima leitura ou navegação.
6. `browser_close({"all":true})` fecha, no fim, todas as abas que você abriu.

Já sabe os próximos passos? Mande todos de uma vez: `browser_batch({"steps":[{"tool":"browser_type","arguments":{"label":"E-mail","text":"a@b.c"}},{"tool":"browser_click","arguments":{"label":"Entrar"}},{"tool":"browser_wait","arguments":{"text":"Bem-vindo"}}]})`.

## Suas abas e as dos outros

- Todos os projetos e agentes usam o mesmo navegador. Você só age nas suas abas; as de agentes de outros terminais são recusadas.
- Abas do usuário aparecem em `browser_status` com `opened_by_you: false`. Só aja nelas, com `target_id`, se ele pediu.
- Subagentes dividem a sua página atual. Se dois trabalham ao mesmo tempo, cada um abre a sua e passa o `target_id` em toda chamada.
- Um link que abre outra aba cria a aba em segundo plano, no seu grupo. Ache-a em `browser_status`.
- `browser_show()` traz a aba para a frente. Interrompe o usuário: use só se ele pediu, ou para ele fazer login.

## Qual ferramenta usar

- **Achar pelo nome:** `browser_click({"label":"Salvar"})` dispensa a leitura quando o nome é único.
- **Tamanho de tela:** `browser_resize({"device":"celular"})` ou `browser_resize({"width":1024,"height":768})`. Vale até `browser_resize({"reset":true})`.
- **Comparar breakpoints:** `browser_screenshot({"widths":[390,768,1280],"full_page":true})` devolve uma imagem por largura.
- **Tema escuro:** `browser_resize({"theme":"dark"})`.
- **O que faltar:** `browser_cdp({"method":"Network.emulateNetworkConditions","params":{"offline":false,"latency":400,"downloadThroughput":50000,"uploadThroughput":20000}})` envia qualquer comando do DevTools à página, e o ajuste dura.
- **Preencher:** `browser_type` serve para texto, data (`2026-12-24`), hora, cor e listas (`text` é a opção). Ele confere o valor e o devolve.
- **Marcar caixa ou opção:** `browser_click`.
- **Arquivo:** `browser_upload({"files":["C:/pasta/foto.png"]})`.
- **Passar o mouse, dois cliques, botão direito:** `browser_click` com `action`.
- **Atalhos:** `browser_press({"key":"Control+k"})`. A resposta diz qual elemento recebeu a tecla.
- **Só um pedaço da tela:** `browser_screenshot({"selector":"#menu"})`.
- **Página longa:** `browser_read({"offset":20000})` continua o texto. `query` filtra os elementos pelo nome.
- **Esperar sumir:** `browser_wait({"text":"Carregando","gone":true})`.

## Quando algo dá errado

- **A página mostra erro:** `browser_console({"only_errors":true})`, depois `browser_network({"only_failed":true})`.
- **Ver o corpo de uma resposta:** pegue o `id` em `browser_network` e chame `browser_network({"id":"..."})`. Só há corpo das requisições feitas depois que você abriu ou leu a página.
- **"A página caiu":** ela já foi recarregada. Rode `browser_read` e siga.
- **Página que não existe mais:** a aba foi fechada. Abra de novo com `browser_open`.
- **Página recarregou sozinha:** o Kikito libera uma aba parada há muito tempo e a recria quando você volta. O que não estava salvo se perde.
- **Login, senha, CAPTCHA:** mostre a aba com `browser_show()` e peça ao usuário para fazer isso. O login fica salvo para os próximos usos.
- **confirm e prompt:** são recusados, a menos que você passe `accept_dialogs: true`.

## Playwright

Um script pode usar este navegador: `chromium.connectOverCDP(endpoint)`, com o `endpoint` de `browser_status`. Por esse caminho não há separação de abas: ele enxerga as de todos. Abra a sua com `browser_open`, ache-a pelo endereço em `context.pages()` e não chame `close()` nas outras. Para testes que rodam sozinhos, prefira o navegador do próprio Playwright.
