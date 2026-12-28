# Controlar o Kikito

`kikito_action` executa uma ação no Kikito aberto. `kikito_actions({"filter":"tab"})` lista as ações com o formato dos parâmetros.

## Exemplos

- **Projetos:** `kikito_action({"action":"project.list"})`
- **Abrir um arquivo para o usuário:** `kikito_action({"action":"file.open","params":{"path":"C:/projeto/src/main.rs","line":10}})`
- **Mostrar um painel:** `kikito_action({"action":"surface.panel.open","params":{"panel":"git"}})`. Os painéis são git, containers, designs, ambientes, api, pull_requests (revisão e CI dos pull requests), conversas (busca em todas as conversas do Claude) e copias (as worktrees do projeto). Para apagar uma worktree, peça ao usuário para limpar por esse painel: ele guarda o que não foi commitado, e `git worktree remove --force` não guarda. Uma worktree criada à mão nasce sem `.env` e sem dependências; o botão Preparar desse painel traz os dois.
- **Trazer uma aba do navegador para a frente:** `kikito_action({"action":"surface.browser.select","params":{"target_id":"..."}})`
- **Deixar um comando pronto no terminal:** `kikito_action({"action":"input.insert","params":{"text":"npm test"}})`. O texto fica na linha e o usuário aperta Enter. Para rodar você mesmo, use o seu shell.
- **Listar e ativar abas:** `tab.list`, depois `tab.activate` com `{"mode":"target"}` e o alvo.

## Alvo

Sem `target`, vale a janela e a aba ativas. Para escolher: `{"tab":{"type":"index","index":0}}` ou `{"tab":{"type":"id","id":"..."}}`, com o id que `tab.list` devolveu. Com mais de uma janela e o Kikito em segundo plano, informe também a janela: `{"window":{"type":"index","index":0}}`.

## Atualização

`kikito_update_check()` só consulta. `kikito_update({"confirm":true})` fecha o Kikito e todos os agentes abertos nele, inclusive você. Peça ao usuário antes.
