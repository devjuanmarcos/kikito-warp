# Navegador do Kikito

É o navegador do projeto, o mesmo que o usuário vê. As abas que você abre ficam no grupo do seu terminal.

## Passo a passo

1. `browser_open({"url":"localhost:3000"})` abre uma aba nova. Ela vira a página atual das próximas chamadas.
2. `browser_read()` devolve o texto e os elementos numerados (`ref`).
3. Aja pelo número: `browser_click({"ref":4})`, `browser_type({"ref":2,"text":"Ana"})`.
4. `browser_wait({"text":"Salvo"})` espera o resultado aparecer.
5. Leia de novo. Os números valem até a próxima leitura ou navegação.
6. `browser_close()` fecha a aba quando terminar.

## Qual ferramenta usar

- **Preencher:** `browser_type` serve para texto, data (`2026-12-24`), hora, cor e listas (`text` é a opção). Ele confere o valor e o devolve.
- **Marcar caixa ou opção:** `browser_click`.
- **Arquivo:** `browser_upload({"files":["C:/pasta/foto.png"]})`.
- **Passar o mouse, dois cliques, botão direito:** `browser_click` com `action`.
- **Atalhos:** `browser_press({"key":"Control+k"})`. A resposta diz qual elemento recebeu a tecla.
- **Tela de celular:** `browser_screenshot({"width":390,"height":844,"mobile":true})`.
- **Só um pedaço da tela:** `browser_screenshot({"selector":"#menu"})`.
- **Página longa:** `browser_read({"offset":20000})` continua o texto. `query` filtra os elementos pelo nome.
- **Esperar sumir:** `browser_wait({"text":"Carregando","gone":true})`.

## Quando algo dá errado

- **A página mostra erro:** `browser_console({"only_errors":true})`, depois `browser_network({"only_failed":true})`.
- **Ver o corpo de uma resposta:** pegue o `id` em `browser_network` e chame `browser_network({"id":"..."})`. Só há corpo das requisições feitas depois que você abriu ou leu a página.
- **"A página caiu":** ela já foi recarregada. Rode `browser_read` e siga.
- **Página que não existe mais:** o Kikito libera abas ocultas por muito tempo. Abra de novo com `browser_open`.
- **Login, senha, CAPTCHA:** peça ao usuário para fazer isso na aba. O login fica salvo para os próximos usos.
- **confirm e prompt:** são recusados, a menos que você passe `accept_dialogs: true`.

As abas do usuário também aparecem em `browser_status`. Só aja nelas (com `target_id`) se ele pediu.
