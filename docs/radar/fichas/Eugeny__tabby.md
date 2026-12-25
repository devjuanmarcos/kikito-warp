# Eugeny/tabby

| Campo | Valor |
|---|---|
| Área | terminais |
| Estrelas | 75966 em 2026-12-24 |
| Último push | 2026-12-23 |
| Licença | MIT · pode adaptar código |
| Stack | TypeScript, Angular, Electron, xterm.js |
| Windows | sim (README; modo portátil com pasta `data`) |

## O que é
Terminal com perfis locais, SSH, serial e telnet, e plugins. Restaura abas e divisões ao reabrir.

## Como funciona
Cada aba sabe gerar um "token de recuperação"; o serviço salva a lista e, ao abrir, pergunta a cada provedor quem sabe recriar o token (`tabby-core/src/services/tabRecovery.service.ts`, `tabby-local/src/recoveryProvider.ts`). Os processos não sobrevivem: volta o desenho e o texto.

## O que aproveitar no Kikito

### Restaurar aba com o texto que estava na tela
- **O que a pessoa ganha:** ao reabrir, vê o que tinha acontecido.
- **Como fizeram:** serializam o buffer do xterm com no máximo 1000 linhas e sem a tela alternativa (`tabby-terminal/src/frontends/xtermFrontend.ts`, `saveState`); divisões são salvas como árvore (`tabby-core/src/components/splitTab.component.ts`).
- **Detalhe que importa:** excluir a tela alternativa evita restaurar um `vim` ou TUI congelado. O token guarda também título, cor, ícone e aba fixada. Um provedor que quebra não derruba os outros.

### Progresso na aba
- **O que a pessoa ganha:** acompanha build ou download sem abrir a aba.
- **Como fizeram:** OSC 9;4 manda; sem ele, adivinham por `NN%` na saída (`tabby-terminal/src/api/baseTerminalTab.component.ts`); a barra some após 5 s sem atualização (`tabby-core/src/components/baseTab.component.ts`).
- **Detalhe que importa:** a adivinhação é desligada na tela alternativa e quando o programa já reportou progresso.

### Digitar em vários painéis de uma vez
- **O que a pessoa ganha:** o mesmo comando em todos os painéis.
- **Como fizeram:** `tabby-terminal/src/services/multifocus.service.ts` (`focusAllPanes`, repasse de `sendInput`).

## Ressalvas
- A busca (`tabby-terminal/src/components/searchPanel.component.ts`) é só do terminal atual, com regex e palavra inteira.
- Não há sessão persistente local: fechar o app encerra o processo (inferido do desenho de recuperação; `tabby-local/src/session.ts` não foi lido a fundo).
