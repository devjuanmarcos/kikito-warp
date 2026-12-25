# sderosiaux/chrome-agent

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 101 em 2026-12-25 |
| Último push | 2026-10-12 |
| Licença | MIT · pode adaptar código |
| Stack | Rust |
| Windows | não confirmado: `src/daemon.rs` usa soquete Unix |

## O que é
Linha de comando em Rust que controla o Chrome por CDP, relê a página após cada ação e diz o que aconteceu. Também grava tarefas e as repete sem LLM.

## Como funciona
A leitura dá um identificador a cada elemento (`src/element_ref.rs`). Depois da ação, `src/commands/diff.rs` compara as duas árvores e `src/verdict.rs` resume numa palavra. As tarefas gravadas ficam em `src/macros.rs` e rodam em `src/macros_run.rs`.

## Respostas às perguntas

**2. Conexão.** Processo de fundo com 5 min de inatividade e pulsação a cada 2 s (`src/daemon.rs`).

**5. Ref e diferença.** O identificador é `n` mais o `backendNodeId` do Chrome. O algoritmo:
1. confere se frame e loader são os mesmos nas duas leituras;
2. se mudaram, ou se não deu para saber, devolve a página nova inteira com aviso;
3. se são iguais, casa os elementos pelo identificador, na ordem do documento;
4. mostra `+` novo, `-` removido, `~ antes -> depois`, quantos mudaram de lugar, a troca de foco e quantos ficaram iguais.

**6. Repetição.** Tarefa em JSON com condições de uma lista fechada: endereço, texto, elemento, valor digitado, arquivo baixado.

## O que aproveitar no Kikito

### Comparar só no mesmo documento
- **O que a pessoa ganha:** o agente não recebe uma diferença falsa depois de navegar.
- **Como fizeram:** a identidade é o par frame e loader; desconhecido conta como diferente. `src/commands/diff.rs`
- **Detalhe que importa:** o endereço engana: muda em página única sem trocar o documento e fica igual ao recarregar.

### Uma palavra para o resultado da ação
- **O que a pessoa ganha:** o agente sabe se o clique funcionou sem pedir captura.
- **Como fizeram:** uma escada de regras escolhe entre mudou, navegou, interceptado, não ficou, sem efeito, igual ou desconhecido, sempre com motivo. `src/verdict.rs`
- **Detalhe que importa:** "sem efeito" só sai com prova de que o clique acertou o alvo. "Igual" descreve a leitura, não a ação.

### Conferir o que ficou no campo
- **O que a pessoa ganha:** máscara ou limite que muda o texto aparece na hora.
- **Como fizeram:** relêem o campo e devolvem pedido, atual e se são idênticos. `src/read_back.rs`
- **Detalhe que importa:** senha, código e cartão voltam mascarados.

### Avisar campo que esvaziou
- **O que a pessoa ganha:** formulário apagado por um clique não passa despercebido.
- **Como fizeram:** contam campos que tinham valor e ficaram vazios. `src/verdict.rs`
- **Detalhe que importa:** não é tratado como falha, porque limpar após enviar é normal.

### Tarefa gravada com condições
- **O que a pessoa ganha:** o mesmo teste de tela roda de novo sem LLM.
- **Como fizeram:** cada passo tem comando e condição; o alvo é papel e nome exatos e únicos. `src/macros_run.rs`
- **Detalhe que importa:** a saída separa "condição não valeu" de "falha ao operar" e lista os passos sem condição.

## Ressalvas
- Poucas estrelas e último push em outubro: serve como fonte de algoritmo, não como dependência.
- `backendNodeId` se repete entre documentos. Nunca usar sozinho como chave.
- Elemento recriado pela página vira remoção mais adição, ainda que pareça igual.
- Reler a página a cada ação custa tempo; não há medida nossa desse custo no WebView2.
