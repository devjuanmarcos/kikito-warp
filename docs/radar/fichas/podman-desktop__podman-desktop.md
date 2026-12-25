# podman-desktop/podman-desktop

| Campo | Valor |
|---|---|
| Área | ambientes |
| Estrelas | 8296 em 2026-12-24 |
| Último push | 2026-12-24 (v1.31.0) |
| Licença | Apache-2.0 · pode adaptar código |
| Stack | Electron, TypeScript, Svelte; extensões |
| Windows | sim: `extensions/compose/src/detect.ts` usa `where.exe` e o pipe `//./pipe/docker_engine` |

## O que é
Aplicativo de mesa para Podman e Docker, com contêineres, pods, imagens e Kubernetes.

## Como funciona
O processo principal fala com os motores; a interface agrupa contêineres pelo rótulo `com.docker.compose.project` (`packages/renderer/src/lib/compose/ComposeActions.svelte`) e mostra logs em xterm.

## O que aproveitar no Kikito

### Logs de vários serviços, alinhados e coloridos
- **O que a pessoa ganha:** uma linha do tempo com o nome do serviço em cada linha.
- **Como fizeram:** `packages/renderer/src/lib/compose/ComposeDetailsLogs.svelte` abre um fluxo por contêiner, cor por índice e nome preenchido até o mais longo.
- **Detalhe que importa:** a falha de um fluxo não derruba os outros. O histórico não é intercalado por horário.

### "Limpar" log que continua limpo
- **O que a pessoa ganha:** limpa, reproduz o erro e vê só o que é novo, mesmo reabrindo o painel.
- **Como fizeram:** `packages/renderer/src/lib/container/ContainerDetailsLogsClear.svelte` pede a última linha com horário e guarda o marco; `packages/renderer/src/lib/container/ContainerDetailsLogs.svelte` reabre com `since`.
- **Detalhe que importa:** usa o relógio do contêiner, não o do computador. O mesmo painel tem busca.

### Ações sobre o grupo compose inteiro
- **O que a pessoa ganha:** iniciar e parar o projeto com um botão.
- **Como fizeram:** `packages/renderer/src/lib/compose/ComposeActions.svelte` age por rótulo, sem precisar do arquivo compose.
- **Detalhe que importa:** mostra Iniciar e Parar conforme haja serviço parado ou rodando, e marca o erro no grupo.

### Limpeza de sobras
- **O que a pessoa ganha:** recuperar disco sem decorar comandos.
- **Como fizeram:** `packages/renderer/src/lib/engine/Prune.svelte`, com confirmação "danger" e escolha entre imagens sem uso ou sem etiqueta.
- **Detalhe que importa:** os volumes são limpeza separada; guardam os bancos, então no Kikito a confirmação deve listar o que sai.

### CPU e memória calculadas direito
- **O que a pessoa ganha:** números contínuos, sem chamar o CLI em laço.
- **Como fizeram:** `packages/renderer/src/lib/container/ContainerStatistics.svelte`: memória menos cache; CPU pelo delta entre amostras vezes o número de núcleos.
- **Detalhe que importa:** a primeira amostra é descartada.

## Ressalvas
A maior parte é Podman e Kubernetes, fora do nosso escopo. Catálogo de extensões, integração Kubernetes e início automático do motor não foram examinados. Verificação de saúde e reinício automático não foram investigados aqui (não confirmado). Nada foi executado.
