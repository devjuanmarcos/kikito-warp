# nhrbuilds/flashbrowse

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 127 em 2026-12-25 |
| Último push | 2026-12-24 |
| Licença | Apache-2.0 · pode adaptar código citando origem |
| Stack | Rust, CDP direto, servidor MCP |
| Windows | não confirmado no código lido |

## O que é
Navegador para agentes, em Rust, cuja especialidade é transformar a árvore de acessibilidade em pouco texto. Projeto novo, criado em 2026-11-08.

## Como funciona
1. Pede `Accessibility.getFullAXTree` e tira duplicatas (`crates/flashbrowse-core/src/tree/compressor.rs`).
2. Numera só o que se pode acionar e tem nó no DOM.
3. Escreve em um de dois formatos (`crates/flashbrowse-core/src/tree/formatter.rs`).
4. Se houver limite de tokens, desce uma escada até caber (`crates/flashbrowse-core/src/tree/budget.rs`).

## Respostas às perguntas

**Formato.** Uma linha por nó:

```
[1] Link: "Hacker News"
Heading 1: Top Stories
```

O formato compacto troca o papel por código curto (`a` link, `b` botão, `tx` campo). O comentário do código cita 13% menos tokens para o mesmo conteúdo.

**Cortes.** Saem nós ignorados, caixas de texto em linha, invólucros sem texto e texto já dito pelo pai. Linha de tabela vira uma linha só, `a | b | c`. A regra declarada é nunca tirar a única cópia de um texto visível.

**Limite de tokens.** A ordem é:
1. formato pedido;
2. formato compacto;
3. compacto sem anotações;
4. ramos inteiros, com página seguinte;
5. aviso dizendo o menor limite que serviria.

A resposta diz qual degrau foi usado e o tamanho total (`crates/flashbrowse-core/src/tree/snapshot.rs`).

**Refs.** Cada documento recebe uma faixa própria de números. Número de página antiga falha, em vez de acertar outro elemento (`crates/flashbrowse-core/src/tree/action_ids.rs`).

## O que aproveitar no Kikito

### Número que não se repete entre páginas
- **O que a pessoa ganha:** o agente não clica no botão errado depois de navegar.
- **Como fizeram:** faixa de números por documento; voltar ao documento recupera a faixa. `crates/flashbrowse-core/src/tree/action_ids.rs`
- **Detalhe que importa:** o `browser_read` do Kikito guarda refs na página e recomeça a contagem. Um ref 3 antigo vale na página nova depois de uma leitura.

### Limite pedido, com escada
- **O que a pessoa ganha:** leitura grande não enche o contexto do agente.
- **Como fizeram:** tentam formatos menores antes de dividir em páginas. `crates/flashbrowse-core/src/tree/formatter.rs`
- **Detalhe que importa:** dividem por ramo inteiro. Corte por caracteres deixa linha pela metade.

### Estimar tokens por tipo de caractere
- **O que a pessoa ganha:** o limite é respeitado em português, chinês ou página cheia de códigos.
- **Como fizeram:** custo por classe de caractere, só com inteiros. `crates/flashbrowse-core/src/tree/budget.rs`
- **Detalhe que importa:** caracteres divididos por quatro erra para menos: o comentário cita 32.251 estimados contra 43.324 reais num artigo.

### Texto da página não imita linha de ação
- **O que a pessoa ganha:** um site não forja um botão na leitura do agente.
- **Como fizeram:** quebras de linha e controles viram `\n` escrito. `crates/flashbrowse-core/src/tree/formatter.rs`
- **Detalhe que importa:** a linha da seta do Kikito já segue essa ideia ao limpar controles, colchetes e aspas.

### Buscar em vez de ler tudo
- **O que a pessoa ganha:** acha um campo com poucas linhas.
- **Como fizeram:** busca por texto, expressão ou papel, com refs e total de achados. `crates/flashbrowse-core/src/tree/search.rs`
- **Detalhe que importa:** expressão inválida é erro, não resultado vazio.

## Ressalvas
- Não há seleção visual pela pessoa no código lido.
- Pouco uso e pouco tempo de vida; os números de economia são do próprio projeto e não foram medidos aqui.
- A árvore de acessibilidade não vê `div` clicável sem papel. O leitor do Kikito, por seletor, pega `onclick` e `tabindex`; trocar um pelo outro perderia isso.
- A estimativa foi calibrada para `cl100k_base`, não para o contador do Claude.
