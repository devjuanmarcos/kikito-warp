# Navegador do Kikito

É o navegador do projeto, o mesmo que o usuário vê. As abas que você abre ficam no grupo do seu terminal e em segundo plano: carregam, rodam e saem na captura sem mudar a tela dele.

## Passo a passo

1. `browser_open({"url":"localhost:3000"})` abre uma aba nova. Ela vira a página atual das próximas chamadas.
2. `browser_read()` devolve o texto e os elementos numerados (`ref`).
3. Aja pelo número: `browser_click({"ref":4})`, `browser_type({"ref":2,"text":"Ana"})`. A resposta diz em `changed` o que mudou na página: textos, elementos novos com o `ref` deles, caixas marcadas. Quase sempre isso dispensa ler de novo.
4. `browser_wait({"text":"Salvo"})` espera o que demora mais que um instante.
5. Os números valem enquanto a página for a mesma, mesmo depois de outras leituras. Se ela for trocada, ou se um número deixar de existir, leia de novo.
6. `browser_close({"all":true})` fecha, no fim, todas as abas que você abriu.

Já sabe os próximos passos? Mande todos de uma vez: `browser_batch({"steps":[{"tool":"browser_type","arguments":{"label":"E-mail","text":"a@b.c"}},{"tool":"browser_click","arguments":{"label":"Entrar"}},{"tool":"browser_wait","arguments":{"text":"Bem-vindo"}}]})`.

## Testar muitas páginas

Para conferir várias páginas, mande tudo numa chamada:

`browser_batch({"urls":["localhost:3000/","localhost:3000/login"],"steps":[{"tool":"browser_wait","arguments":{"text":"Entrar"}}]})`

- Cada endereço abre numa aba própria do **navegador de testes**, roda os passos e fecha. Várias abas rodam ao mesmo tempo.
- A resposta é curta: quantas passaram, quais falharam, em que passo e por quê. Página que não abre ou responde com erro HTTP conta como falha.
- Para colher um valor de cada página, use `browser_eval` como passo: ele volta em `values`.
- Os passos aceitos são os de agir, esperar e conferir. Para ler ou capturar uma página, abra-a sozinha.

O navegador de testes é o Edge do computador, sem janela. Nele não há os logins do usuário, e downloads são recusados.

- `browser_open({"url":"localhost:3000","test":true})` abre uma aba nele. As outras ferramentas funcionam igual, menos `browser_show`.
- `context` separa usuários: `browser_open({"url":"localhost:3000/login","context":"ana"})`. Faça login ali e depois passe `"context":"ana"` em `browser_batch`.
- As abas dividem um limite com os outros agentes. Se não houver lugar, a chamada espera até um minuto. Feche as suas com `browser_close({"all":true})`, que também esquece os logins de teste.
- Depois de 15 minutos sem abas de teste, o navegador fecha e esquece esses logins.

Use a aba comum quando o usuário precisa ver a página ou quando ela depende do login dele.

## Suas abas e as dos outros

- Todos os projetos e agentes usam o mesmo navegador. Você só age nas suas abas; as de agentes de outros terminais são recusadas.
- Abas do usuário aparecem em `browser_status` com `opened_by_you: false`. Só aja nelas, com `target_id`, se ele pediu.
- Várias abas trabalham ao mesmo tempo: chamadas em abas diferentes rodam juntas, e as da mesma aba esperam a vez, na ordem em que chegaram.
- `target_id` vale só para aquela chamada. A página atual é sempre a última que você abriu.
- Subagentes dividem a sua página atual. Se dois trabalham ao mesmo tempo, cada um guarda o `target_id` que `browser_open` devolveu e o passa em toda chamada. Em `browser_batch`, passe uma vez só: ele vale para todos os passos.
- Um link que abre outra aba cria a aba em segundo plano, no seu grupo. Ache-a em `browser_status`.
- `browser_show()` traz a aba para a frente. Interrompe o usuário: use só se ele pediu, ou para ele fazer login.

## Qual ferramenta usar

- **Achar pelo nome:** `browser_click({"label":"Salvar"})` dispensa a leitura quando o nome é único.
- **Tamanho de tela:** `browser_resize({"device":"celular"})` ou `browser_resize({"width":1024,"height":768})`. Vale até `browser_resize({"reset":true})`.
- **Comparar breakpoints:** `browser_screenshot({"widths":[390,768,1280],"full_page":true})` devolve uma imagem por largura.
- **Tema escuro:** `browser_resize({"theme":"dark"})`.
- **O que faltar:** `browser_cdp({"method":"Network.emulateNetworkConditions","params":{"offline":false,"latency":400,"downloadThroughput":50000,"uploadThroughput":20000}})` envia qualquer comando do DevTools à página, e o ajuste dura.
- **Preencher:** `browser_type` serve para texto, data (`2026-12-24`), hora, cor e listas (`text` é a opção). Ele confere o valor e o devolve.
- **Campo sem nome nem seletor:** `browser_type({"x":150,"y":215,"text":"Ana"})` preenche o campo que está nesse ponto da captura de tela.
- **Marcar caixa ou opção:** `browser_click`.
- **Arquivo:** `browser_upload({"files":["C:/pasta/foto.png"]})`.
- **Passar o mouse, dois cliques, botão direito:** `browser_click` com `action`.
- **Atalhos:** `browser_press({"key":"Control+k"})`. A resposta diz qual elemento recebeu a tecla.
- **Só um pedaço da tela:** `browser_screenshot({"selector":"#menu"})`.
- **Página longa:** `browser_read({"offset":20000})` continua o texto. `query` filtra os elementos pelo nome.
- **Esperar sumir:** `browser_wait({"text":"Carregando","gone":true})`.

## Quando algo dá errado

- **"O elemento 7 mudou desde a leitura":** a lista trocou o que estava naquela linha. Leia de novo e confira o número. Um `ref` nunca passa a valer para outro elemento, nem depois de navegar.
- **"Resultado desconhecido":** a ação foi enviada e a página não confirmou. Ela pode ter sido feita: confira com `browser_read` antes de repetir. Qualquer outro erro de tempo quer dizer que a ação não chegou a ser enviada.
- **"Não começou":** a chamada passou do prazo na fila da mesma página. Nada foi feito; pode repetir.
- **A página mostra erro:** `browser_console({"only_errors":true})`, depois `browser_network({"only_failed":true})`.
- **Ver o corpo de uma resposta:** pegue o `id` em `browser_network` e chame `browser_network({"id":"..."})`. Só há corpo das requisições feitas depois que você abriu ou leu a página.
- **"A página caiu":** ela já foi recarregada. Rode `browser_read` e siga.
- **Página que não existe mais:** a aba foi fechada. Abra de novo com `browser_open`.
- **Página recarregou sozinha:** o Kikito libera uma aba parada há muito tempo e a recria quando você volta. O que não estava salvo se perde.
- **Login, senha, CAPTCHA:** mostre a aba com `browser_show()` e peça ao usuário para fazer isso. O login fica salvo para os próximos usos.
- **confirm e prompt:** são recusados, a menos que você passe `accept_dialogs: true`.

## Playwright

Para um roteiro longo ou dezenas de abas, use um script: `browser_playwright()` devolve um endereço só seu e um exemplo pronto.

```js
const { chromium } = require('playwright');
const browser = await chromium.connectOverCDP(endpoint);
const context = browser.contexts()[0];
const page = await context.newPage();
await page.goto('http://localhost:3000');
await page.close();
await browser.close(); // só desconecta
```

- O script só enxerga as suas abas, e as novas abrem em segundo plano no seu grupo. As que ele não fechar continuam abertas, e valem também para as ferramentas `browser_*`.
- Há um contexto só, com os logins do usuário: use `browser.contexts()[0]`. `newContext()` é recusado.
- Cookies: só dos sites que as suas abas visitaram, e os de `localhost`. Limpar todos é recusado, porque apagaria os logins do usuário.
- Uma aba que a página abrir aparece em `context.on('page')`, mas não em `page.waitForEvent('popup')`.
- Downloads vão para a pasta do navegador; o Playwright não os captura.
- O endereço vale enquanto a sua sessão durar. Quem o tiver controla as suas abas: não o grave no projeto.
- Este endereço é o do navegador do usuário, não o de testes. Para testes que precisam de um navegador limpo, prefira `browser_batch` com `urls` ou o navegador do próprio Playwright.
