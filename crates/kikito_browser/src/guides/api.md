# API: como montar a coleção de um projeto

A aba API é o cliente HTTP do Kikito (no lugar do Postman ou do Insomnia). Ela lê os arquivos de
<projeto>/.kikito/api e se atualiza sozinha quando eles mudam. Use as ferramentas api_*: elas
gravam no formato certo. Não procure o formato no disco nem escreva os arquivos à mão.

## Das rotas do código para a coleção
1. api_list: veja se já existe coleção, pastas e ambientes.
2. Existe OpenAPI/Swagger, coleção do Postman ou exportação do Insomnia? Use api_import (path ou
   url, como http://localhost:5000/swagger/v1/swagger.json) e depois só complete com api_save.
3. Senão, leia o código e levante TODAS as rotas: método, caminho completo (com o prefixo do
   controller ou router), query, corpo, autenticação. Confira a contagem com o código.
4. api_save com todas de uma vez (até 1000 por chamada). Uma pasta por controller ou módulo.
   Com dry_run: true dá para conferir antes.
5. Veja na resposta undefined_variables (variáveis sem valor) e notes. Um {id} de rota pode ficar
   sem valor: o usuário preenche na hora, ou passe em api_run.
6. api_run na requisição de login, se houver (ele não faz o login sozinho; o token capturado vale
   para o ambiente usado), e depois em uma rota de leitura, para provar que funciona. As outras que
   gravam, apagam ou enviam mensagens, só com o acordo do usuário, e nunca em produção por conta
   própria.

Rodar de novo é seguro: a mesma rota (método + caminho) é atualizada, não duplicada. O que você não
enviar fica como está. api_import só preenche o que está vazio.

## Exemplo de api_save
```json
{
  "collection": "Loja API",
  "environments": [
    { "name": "Base", "variables": [
      { "name": "baseUrl", "value": "http://localhost:5000" },
      { "name": "senhaAdmin", "secret": true },
      { "name": "token", "from": { "request": "POST /auth/login", "path": "$.token" } }
    ] },
    { "name": "Produção", "variables": [
      { "name": "baseUrl", "value": "https://api.exemplo.com" }
    ] }
  ],
  "requests": [
    { "folder": "Auth", "name": "Entrar", "method": "POST", "url": "/auth/login",
      "body": { "email": "admin@exemplo.com", "password": "{{senhaAdmin}}" },
      "tests": "status == 200\njson $.token exists" },
    { "folder": "Clientes", "name": "Listar clientes", "method": "GET", "url": "/clientes",
      "params": [{ "name": "pagina", "value": "1" }, { "name": "busca", "enabled": false }],
      "auth": { "type": "bearer", "token": "{{token}}" } },
    { "folder": "Clientes", "name": "Buscar cliente", "method": "GET", "url": "/clientes/{id}",
      "auth": { "type": "bearer", "token": "{{token}}" } }
  ]
}
```

## Campos
- url: a rota do código serve; {id}, {id:int}, :id, <int:id> e [id] viram {{id}}, e um caminho
  sem endereço ganha {{baseUrl}} na frente.
- Variáveis: {{nome}} em url, params, headers, auth e body. Uma variável não resolve outra dentro
  do próprio valor.
- body: o JSON direto; ou { "type": "json" | "text" | "form" | "graphql" | "none", "content": … }. Se a
  ordem dos campos importar, envie o JSON como texto. Não existe multipart nem envio de arquivo.
- body graphql: { "type": "graphql", "content": "query P($id: ID!) { … }", "variables": { "id": "1" } }.
  Para conhecer o servidor, api_run com graphql_schema: true devolve o esquema dele.
- auth: none, bearer, basic ou oauth2. Chave de API vai em headers ou params, como {{apiKey}}.
- auth oauth2: grant client_credentials (o Kikito pede o token ao enviar) ou authorization_code
  com PKCE (o usuário entra uma vez pelo navegador, na aba Auth da requisição). O token fica fora
  do git, um por ambiente, é renovado sozinho e nunca aparece nas respostas. Se api_run disser que
  falta entrar, peça ao usuário; não tente fazer o login por ele.
- A autenticação é por requisição: não há herança de pasta ou coleção.

## WebSocket
Uma requisição com method "WS" abre um WebSocket (http vira ws, https vira wss) com o mesmo login,
headers e cookies; o body é a mensagem que o usuário envia pela aba. api_run conecta, envia
messages em ordem (JSON vai como texto; padrão: o body), espera wait_messages respostas (padrão: 1),
desliga e devolve a conversa: ↑ enviada, ↓ recebida. Com messages: [] só escuta.

## Cookies
api_run guarda os cookies que recebe e os devolve nas próximas requisições, como um navegador:
domínio, caminho, validade e Secure valem, e cada ambiente tem os seus. Eles são os mesmos da aba
API. Um login por cookie funciona sem variável nenhuma. clear_cookies: true começa sem sessão. Os
valores não aparecem nas respostas; cookies_sent traz só os nomes. Um header Cookie escrito na
requisição vai no lugar deles.

## Asserções (tests), uma por linha
```
status == 200 | status < 300 | status 2xx
time < 500
body contains "texto"
header content-type contains "json" | header x-request-id exists
json $.id exists | json $.itens[0].status == "ativo" | json $.total > 0
```

## Ambientes
Base vale para todos; os outros herdam dela e mudam só o que difere (em geral, baseUrl). Usuário e
senha de desenvolvimento vão em Local, para a produção não os herdar. Sem environment, api_run usa
o mesmo ambiente em que a aba abre, e a resposta diz qual foi. O endereço de produção
não se adivinha: procure na configuração do projeto ou pergunte ao usuário.

## Segredos
Os arquivos de .kikito/api vão para o git. Nunca ponha senha, token ou chave neles: use {{variavel}}
e declare-a com secret: true. Se vier um valor literal, api_save o guarda em .kikito/api/.local
(fora do git) e deixa a variável no lugar. Um segredo que o usuário digitou na aba fica no Cofre do
Kikito e não é lido por agentes: api_run avisa quando faltar.

## Resto
- api_read mostra uma requisição inteira; api_move move e renomeia; api_delete exclui, e só com
  confirm: true.
- key é pasta/arquivo, como "clientes/buscar-cliente". Onde se pede uma requisição também valem
  "GET /clientes/{id}" e o nome.
- http_request envia uma requisição avulsa, sem salvar.
- Dois exemplos da mesma rota ("Login certo", "Login errado"): envie os dois na mesma chamada ou
  marque o novo com separate: true.
