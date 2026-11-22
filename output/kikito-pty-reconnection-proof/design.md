# Reconexão de terminais no Windows — levantamento

A prova `proof.py` demonstra que um processo independente pode manter um ConPTY e o mesmo shell ativos após a falha de um cliente. Ela não usa código de produção nem prova a restauração da interface do Kikito.

## Pontos de integração existentes

- `crates/warp_terminal/src/local_tty/windows/mod.rs`: o processo da interface cria e encerra o ConPTY, possui o pipe e acompanha o shell.
- `crates/warp_terminal/src/local_tty/spawner.rs`: no Windows o PTY é criado diretamente; o terminal server Unix é um processo subordinado que encerra quando o pai desaparece e não fornece a reconexão necessária.
- `app/src/app_state.rs`: cada painel de terminal persistido já contém um UUID. A restauração precisa associar esse identificador à sessão viva, distinguindo recuperação de criação de sessão nova.
- `app/src/terminal/local_tty/terminal_manager.rs`: a criação atual instancia um PTY e inicializa o shell. A reconexão deve evitar reinicializar ou encerrar o shell existente.
- `crates/warp_terminal/src/local_tty/event_loop.rs`: o fluxo de bytes é interpretado pelo modelo da interface. Reexecutar bytes antigos pode repetir eventos e comandos de integração do shell; é necessário desenhar uma forma segura de reconstruir o estado visual.

## Propriedades a implementar e verificar

1. Um processo independente mantém handles ConPTY e shell; a morte inesperada da interface não encerra a sessão.
2. Apenas o usuário autorizado acessa os canais locais; identificadores públicos não são usados como segredo.
3. O serviço continua consumindo a saída sem interface, com limite de memória e política explícita de perda ou persistência de dados.
4. Uma nova interface redescobre sessões pelo UUID persistido, reconecta cada painel uma única vez e restaura a tela sem repetir efeitos colaterais.
5. Fechar um painel ou sair normalmente encerra apenas as sessões pretendidas; uma queda e uma atualização não deixam processos órfãos sem política de limpeza.
6. Redimensionamento, saída do shell, entrada, WSL, múltiplos painéis, conexão concorrente e falhas parciais têm testes com processos reais.
7. A mudança não promete preservar processos quando o próprio shell, o servidor de sessões, o sistema operacional ou a máquina forem encerrados.

A prova não resolve o protocolo, controle de acesso, persistência de metadados, reconstrução visual ou os casos de encerramento e reconexão acima.
