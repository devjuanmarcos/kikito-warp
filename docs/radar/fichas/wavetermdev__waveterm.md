# wavetermdev/waveterm

| Campo | Valor |
|---|---|
| Área | terminais |
| Estrelas | 22871 em 2026-12-24 |
| Último push | 2026-12-23 |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | Go (servidor `wsh`) + TypeScript/Electron |
| Windows | sim para o app (README: Windows 10 1809 ou mais novo); sessão durável local não |

## O que é
Terminal em blocos (terminal, arquivos, web, IA) com conexões remotas. O diferencial para nós é a sessão remota durável e os selos (badges) que qualquer script acende em um bloco ou aba.

## Como funciona
Cada bloco tem um controlador. No durável (`pkg/blockcontroller/durableshellcontroller.go`) o shell pertence a um "job manager" separado (`pkg/jobmanager/jobmanager.go`); o app guarda o `JobId` no bloco e, ao voltar, pergunta se o gerenciador ainda roda e reconecta (`pkg/jobcontroller/jobcontroller.go`).

## O que aproveitar no Kikito

### Selo na aba, acendido por qualquer comando
- **O que a pessoa ganha:** um script, hook do Claude Code ou build marca a aba certa, e a marca some quando ela olha.
- **Como fizeram:** `wsh badge` publica um evento com ícone, cor, prioridade e `--beep` (`cmd/wsh/cmd/wshcmd-badge.go`); a aba mostra os selos ordenados por prioridade e há limpeza ao focar (`frontend/app/store/badge.ts`); o guardado é só em memória (`pkg/wcore/badge.go`).
- **Detalhe que importa:** `--pid` apaga o selo quando o processo morre, mas é recusado no Windows. No Kikito dá para fazer com Job Object ou espera no handle do processo.

### Sessão durável com dono separado do app
- **O que a pessoa ganha:** fechar ou reiniciar o app não mata o que está rodando.
- **Como fizeram:** estado "tenho um JobId" e três caminhos: reconectar se o gerenciador vive, não subir nada se morreu, ou subir outro só com `force` (`pkg/blockcontroller/durableshellcontroller.go`). Saída vai para arquivo circular por bloco e há buffer circular com controle de fluxo (`pkg/jobmanager/cirbuf.go`).
- **Detalhe que importa:** não reiniciar sozinho um shell morto evita "ressuscitar" algo que a pessoa não pediu. Trabalhos sem bloco só são apagados depois de aparecerem como órfãos em duas rodadas seguidas (`pruneUnusedJobs` em `pkg/jobcontroller/jobcontroller.go`).

### Separador na reconexão
- **O que a pessoa ganha:** enxerga onde acabou a saída antiga e começou a sessão nova.
- **Como fizeram:** `writeSessionSeparatorToTerminal` e mensagens em cinza escritas no próprio histórico (`pkg/jobcontroller/jobcontroller.go`); não escreve se o arquivo está vazio.

## Ressalvas
- A sessão durável **exige conexão remota**: o controlador recusa a local, e `pkg/jobmanager/jobmanager_windows.go` devolve "daemonize not supported on windows". Para o Kikito vale o desenho, não o código.
- `frontend/app/element/search.tsx` foi baixado, mas busca em todos os terminais não foi encontrada (não confirmado que não exista).
- Última versão publicada é a v0.14.5, de 2026-04-16.
