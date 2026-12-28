# Guia do MCP do Kikito

Comece pela área da tarefa e leia o guia dela com `kikito_guia({"topico":"navegador"})`.

| Preciso de… | Área | Primeira chamada |
| --- | --- | --- |
| Ver, testar ou operar uma página | `navegador` | `browser_open` ou `browser_status` |
| Subir ou parar os serviços do projeto | `ambientes` | `ambientes_list` |
| Pôr as rotas na aba API (como no Postman ou Insomnia) e testar | `api` | `api_list` |
| Ver tabelas e consultar o banco do projeto | `banco` | `banco_list` |
| Ver a revisão e o CI de um pull request | `pull_requests` | `pr_list` |
| Olhar um container | `docker` | `docker_ps` |
| Criar ou mudar uma tela | `designs` | `designs_list` |
| Mexer no próprio Kikito (abas, painéis, tema) | `kikito` | `kikito_actions` |

## O que vale para todas

- **Projeto:** sem `project`, vale o projeto da pasta onde você foi aberto.
- **Instância:** sem `instance_id`, vale o Kikito aberto por último.
- **Erros:** o texto diz o que fazer a seguir. Parâmetro com nome errado também dá erro, em vez de ser ignorado.
- **O que apaga** (remover container, remover ambiente, atualizar o Kikito) exige `confirm: true`. Peça ao usuário antes.
- **Git, arquivos e comandos:** use o seu próprio shell. O Kikito não repete essas ferramentas.
