# Designs

São os artefatos e design systems do Claude ligados ao projeto. Ficam em `.kikito/designs.json`.

## Antes de criar ou mudar uma tela

1. `designs_list()` devolve `main_design_system`.
2. Abra esse link com a sua ferramenta de artefatos e siga as cores, os textos e os componentes dele.
3. Se não houver principal, veja `suggested_by_name` e pergunte ao usuário qual usar.

## Ligar um design ao projeto

```json
{"artifacts":[{"url":"https://claude.ai/code/artifact/...","title":"Sistema Loja","type":"Design System"}],"main":"https://claude.ai/code/artifact/..."}
```

- `designs_link` com `main` também troca o principal.
- `designs_unlink` só tira do projeto. O artefato continua na conta.

## Atualizar a lista da conta

O Kikito não lê a conta sozinho. Liste os artefatos com a sua ferramenta e envie a `designs_sync`. Se forem muitos, envie em partes, com `append: true` da segunda em diante. Depois, `designs_list({"search":"loja"})` procura na lista inteira.
