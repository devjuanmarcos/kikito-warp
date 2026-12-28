# Ambientes de desenvolvimento

Um ambiente é a lista de serviços do projeto (banco, API, front) com ordem e portas. Fica em `.kikito/ambientes.yaml`, que vai para o Git. Cada serviço roda em um terminal próprio, dentro da tela do ambiente (painel Ambientes), sem criar aba.

## Usar um que já existe

1. `ambientes_list()` mostra os salvos.
2. `ambientes_start({"name":"Dev","wait_secs":120})` inicia e espera ficar pronto.
3. O estado vem na resposta:
   - `rodando`: use os endereços em `url`.
   - `iniciando`: espere mais com `ambientes_status({"name":"Dev","wait_secs":60})`.
   - `precisa de atenção`: leia `ambientes_logs({"name":"Dev","service":"API"})`, corrija e chame `ambientes_restart({"name":"Dev","service":"API"})`.
   - `esperando o usuário conferir os comandos`: peça ao usuário para clicar em confiar no painel Ambientes. Você não pode fazer isso por ele. O pedido fica aberto até ele responder ou o Kikito fechar; `ambientes_status` com `wait_secs` espera a resposta.
   - `parado`: leia `note`, que diz se o usuário cancelou o pedido ou se já há containers rodando fora do ambiente.
4. `ambientes_stop({"name":"Dev"})` para tudo.

Para um erro que passa por mais de um serviço, `ambientes_logs({"name":"Dev","tail":200})` junta a saída de todos por horário (`14:02:11 API | ...`). O log de containers pode ficar de fora; a resposta avisa, e `docker_logs` lê.

## Montar um novo

1. `ambientes_detect()` sugere serviços a partir do Docker Compose e do `package.json`.
2. Leia o README para conferir ordem, portas e migrations.
3. Salve:

```json
{"environment":{"nome":"Dev","servicos":[
  {"nome":"Banco","tipo":"container","comando":"docker compose up -d db","porta":5432},
  {"nome":"Migrations","tipo":"preparacao","comando":"npm run migrate","depois_de":["Banco"],"pronto":"termina"},
  {"nome":"API","comando":"npm run dev -- --port {porta}","pasta":"api","porta":4000,"depois_de":["Migrations"],"pronto":"/health"},
  {"nome":"Front","comando":"npm run dev","pasta":"web","porta":3000,"variaveis":{"API_URL":"http://localhost:{API.porta}"}}
]}}
```

- `ambientes_save` troca o ambiente inteiro que tiver o mesmo nome. Para editar, leia com `ambientes_list`, mude e salve completo.
- `"reiniciar": 3` num serviço do tipo comando faz o Kikito rodá-lo de novo, até 3 vezes seguidas, se ele cair depois de pronto. Falha na primeira subida e Ctrl+C no terminal não reiniciam. `falls` em `ambientes_status` diz quantas vezes caiu: se crescer, leia `ambientes_logs` e corrija a causa.
- Mudar os comandos faz o Kikito pedir a confirmação do usuário de novo.
- Não coloque senhas no arquivo. Use o `.env` do projeto.
- `ambientes_remove` apaga o ambiente do arquivo e exige `confirm: true`.
