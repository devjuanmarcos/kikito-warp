# go-task/task

| Campo | Valor |
|---|---|
| Área | projeto |
| Estrelas | 16500 em 2026-12-24 |
| Último push | 2026-12-24 |
| Licença | MIT · pode adaptar código |
| Stack | Go |
| Windows | sim: `internal/sysinfo/uid_win.go`; a API mostra PowerShell no repositório |

## O que é
Executor de tarefas descritas em `Taskfile.yml`, com dependências, "só roda se mudou" e modo de observação.

## Como funciona
Procura o arquivo subindo pastas (`internal/fsext/fs.go`, nomes em `taskfile/taskfile.go`), lista tarefas (`help.go`) e executa; `watch.go` reexecuta ao salvar.

## O que aproveitar no Kikito

### Descobrir as tarefas do projeto
- **O que a pessoa ganha:** abrir o projeto e ver os botões das tarefas, sem cadastrar.
- **Como fizeram:** oito nomes aceitos em ordem (`taskfile/taskfile.go`), subindo até a raiz e parando se o dono da pasta mudar (`internal/fsext/fs.go`). Há saída em JSON com nome, descrição, apelidos, linha e arquivo (`internal/editors/output.go`).
- **Detalhe que importa:** não precisamos ler o YAML: `task --list-all --json` entrega tudo, se o `task` estiver instalado. O mesmo painel pode somar scripts do `package.json` e alvos de outras ferramentas.

### Estado "em dia" na lista
- **O que a pessoa ganha:** ver quais tarefas precisam rodar.
- **Como fizeram:** `up_to_date` calculado em paralelo, em modo que não grava (`help.go`); compara resumo dos arquivos fonte e exige que os gerados existam (`internal/fingerprint/sources_checksum.go`).
- **Detalhe que importa:** listar nunca pode salvar o resumo, ou a próxima execução pula trabalho. Para listagem rápida há `--no-status`.

### Reexecutar ao salvar
- **O que a pessoa ganha:** testes ou build rodando sozinhos enquanto o agente edita.
- **Como fizeram:** observam só as pastas das fontes (das dependências também), juntam a rajada de eventos em uma execução, ignoram `.git`, `node_modules` e `.task`, cancelam a execução anterior e começam outra. Intervalo padrão de 100 ms; a cada 5 s procuram pastas novas. `watch.go`
- **Detalhe que importa:** com agentes gravando muitos arquivos, 100 ms é pouco: usar um intervalo maior. Cancelar antes de reiniciar evita builds empilhados (importante com o limite de RAM).

## Ressalvas
A observação só existe enquanto o processo roda. Não li o encerramento da árvore de processos no Windows (não confirmado).
