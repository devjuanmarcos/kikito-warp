# sourcegit-org/sourcegit

| Campo | Valor |
|---|---|
| Área | git |
| Estrelas | 6893 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | C#, Avalonia |
| Windows | sim: `src/Native/Windows.cs` |

## O que é
Cliente Git gráfico completo e leve. É o mais próximo do painel do Kikito: chama o `git` do sistema e desenha a própria interface.

## Como funciona
Cada ação é uma classe em `src/Commands` que monta argumentos para o `git` (`src/Commands/Command.cs`); o estado de tela fica em `src/ViewModels`.

## O que aproveitar no Kikito

### Rebase interativo visual sem reimplementar o Git
- **O que a pessoa ganha:** arrastar commits, juntar, renomear, apagar, e aplicar de uma vez.
- **Como fizeram:** a tela grava um JSON com as ações dentro de `.git`; o `git rebase -i --autosquash --autostash` é chamado com `sequence.editor` e `core.editor` apontando para o próprio executável, que escreve a lista e as mensagens e sai. `src/Commands/InteractiveRebase.cs`, `src/Models/InteractiveRebase.cs`, `src/App.axaml.cs`
- **Detalhe que importa:** conferem `onto` e `orig-head` antes de usar o JSON, para não aplicar mensagem em outro rebase; trocam `core.commentChar` para mensagens com `#` não serem comidas; `fixup!` e `squash!` já vêm marcados (`src/ViewModels/InteractiveRebase.cs`).

### Editor de conflito de três colunas
- **O que a pessoa ganha:** meu, deles e resultado; em cada bloco escolher um, outro ou os dois em qualquer ordem, desfazer a escolha e salvar já preparando o arquivo.
- **Como fizeram:** leem os marcadores do arquivo de trabalho em regiões e só gravam quando não resta nenhuma sem resolver. `src/ViewModels/MergeConflictEditor.cs`, `src/Models/Conflict.cs`
- **Detalhe que importa:** os rótulos das colunas mudam conforme merge, rebase, cherry-pick ou revert. Recusam binário. O salvar junta as linhas com `\n`; conferir o efeito em arquivo CRLF se adaptarmos.

### Saber se o conflito já foi resolvido por fora
- **O que a pessoa ganha:** arquivo arrumado pelo agente aparece como resolvido, pronto para preparar.
- **Como fizeram:** olham o diff combinado e contam linhas `++<<<<<<<`, `++=======`, `++>>>>>>>`; separam binário. `src/Commands/QueryConflictFileState.cs`
- **Detalhe que importa:** olhar o diff, e não o arquivo, evita falso positivo com marcadores que já existiam no conteúdo.

### Patch por linha nas duas vistas
- **O que a pessoa ganha:** preparar ou descartar seleção no diff unificado ou lado a lado.
- **Como fizeram:** um gerador recebe início, fim, modo (combinado ou um lado) e se é reversão. `src/Models/PatchGenerator.cs`
- **Detalhe que importa:** só habilita se a seleção contém ao menos uma linha alterada no lado escolhido.

## Ressalvas
Sem desfazer geral e sem PR/CI como recurso próprio nos arquivos que vi (não confirmado). Há assistente de IA para mensagem de commit (`src/ViewModels/AIAssistant.cs`), não aprofundado.
