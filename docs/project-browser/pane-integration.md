# Integração da pane do navegador

Mapa de implementação baseado no checkout de 01/12/2026. A pane ainda não foi implementada.
Este documento complementa `impl/project-browser.md`; não substitui seus gates ou critérios.

## Encaixe no aplicativo

A entrada Navegador do projeto deve abrir a área central pelo sistema existente de panes e
splits. Organizações e projetos permanecem na navegação atual. Dentro da pane, a seleção de
grupo distingue uso manual e sessões de terminal; a faixa de abas e a barra de endereço usam
controles e aparência do Kikito. A estrutura visual do RustChrome serve de referência, sem
introduzir uma segunda navegação de organizações nem outro sistema global de temas.

Pontos encontrados no código:

| Local | Integração necessária |
| --- | --- |
| `app/src/browser.rs` e `browser/native.rs` | Consumir `open_project_tab`, observar resultado/erros e solicitar controlador apenas para uma aba já publicada. O coordenador permanece proprietário do runtime. |
| `app/src/pane_group/pane/mod.rs` | Acrescentar tipo, identidade e acesso tipado à pane; implementar `PaneContent` e `BackingView`. Atualizar matches exaustivos de foco, título, acesso e ações. |
| `app/src/pane_group/mod.rs` | Construção, anexação, splits, movimentação e restauração. A pane não pode inventar outro gerenciador de janelas ou projetos. |
| `app/src/app_state.rs` | Representar a referência persistente da pane. A lista de abas continua no snapshot canônico do navegador; handles, leases e targets nunca entram no snapshot da pane. |
| `app/src/persistence/sqlite.rs` | Mapear o tipo persistente da pane e sua referência ao projeto/grupo. Os exemplos transitórios `GitDiff` e `NetworkLog` não são um modelo suficiente: ambos são explicitamente não restauráveis. |
| `app/src/workspace/view/vertical_tabs.rs` | Título/ícone e categoria da pane no sistema de abas existente. |
| `app/src/launch_configs/launch_config.rs` | Tratar explicitamente a nova variante; não converter silenciosamente o navegador em terminal ou documento. |
| `app/src/view_components/submittable_text_input.rs` | Reutilizar o editor de entrada e o evento de envio para endereço/busca, preservando foco e acessibilidade do aplicativo. |
| `app/src/view_components/action_button.rs` | Reutilizar temas existentes dos botões e `Appearance`; não criar cores e temas paralelos. |
| `crates/warpui/src/windowing/winit/browser_input.rs` | Fornecer geometria, recorte, visibilidade e ordem de eventos da pane real; não copiar as coordenadas fixas do probe. |

Esses locais foram identificados por leitura e busca; a lista não certifica que contém todos
os matches afetados. O compilador e os testes de restauração devem verificar a inclusão completa.

## Fluxo da primeira aba

1. Resolver o projeto explicitamente a partir da ação do projeto. Comandos de agentes devem
   resolver o UUID do terminal antes de chegar a esta entrada de confiança da GUI.
2. Para texto da barra, usar `project_browser::omnibox::address`. Entrada vazia mantém a página;
   URLs de comandos de automação continuam usando validação estrita, sem virar busca.
3. Chamar `open_project_tab` e mostrar o estado de gravação sem bloquear a GUI. A resposta reserva
   um ID; não significa que o controlador ou a aba publicada já existem.
4. Após confirmação, observar os metadados e pedir `request_native_page` com a janela real e o
   retângulo calculado pela pane. A criação começa oculta; resultado tardio é revalidado.
5. Exibir a página somente depois de posicionada e vinculada à identidade nativa correspondente.
   Trocar de grupo ou projeto altera a apresentação, preservando o perfil global.

Não ligar a barra apenas a `BrowserPage::navigate`. O coordenador oferece
`select_project_tab`, `navigate_project_tab` e `close_project_tab`, com uma resposta
`PendingTabOperation` que deve ser aguardada sem manter o empréstimo do modelo. Seleção preserva
o controle do agente; navegação e fechamento assumem controle humano. Metadados só são publicados
depois da confirmação da gravação. Navegação exige drenagem dos comandos já emitidos; fechamento
preserva os tokens desses comandos para a limpeza posterior do controlador.

A URL salva representa uma intenção de navegação, não uma confirmação de carregamento. Falha no
envio ao controlador mantém essa intenção e retorna erro. Sem controlador previamente associado,
a pane deve criar a página usando a URL salva. Os eventos de navegação do motor ainda precisam
ser integrados para refletir redirecionamentos, título, carregamento e histórico real.

Neste estágio, uma operação de metadados pendente impede outra gravação pelo coordenador. Essas
entradas são da GUI; elas não implementam a fila concorrente nem a autorização do gateway CDP.
Os 16 testes do coordenador e Clippy do aplicativo passaram; a formatação foi executada por último.

## Pontos de integração ainda sem prova

- A árvore DirectComposition coloca o conteúdo web abaixo da superfície WarpUI. O renderer já
  abre a região nativa sobre fundo opaco, e o probe confirmou overlays acima dessa região
  (`native-surface.md`). A pane real ainda precisa reservar essa região pelo layout existente.
- `BrowserInputSurface` já aplica retângulo e clip herdado ao visual nativo; a prova está em
  `native-viewport.md`. A pane deve fornecer a geometria real, acompanhar visibilidade e validar
  DPI. Não usar as dimensões fixas do probe ou apenas o tamanho total da janela.
- Mover a pane entre janelas precisa tratar a associação do controller à janela original. O host
  atual retém seu parent; não basta trocar um `WindowId` em metadados. Recriação deve respeitar
  drenagem, geração do runtime e proibição de repetir comandos com efeito.
- Foco na barra, no conteúdo, no terminal e nos overlays precisa passar pelos mecanismos da pane.
  `MouseStateHandle` pertence ao estado persistente da view, não a uma criação a cada render.
- Restauração da pane referencia apenas um projeto/grupo ainda válido. A exclusão de projeto
  impede publicação tardia e não apaga cookies ou dados globais dos sites.
- Uma feature Cargo opcional não substitui a política de exposição da UI. Aplicar a mesma
  disponibilidade ao comando, entrada do projeto e pane; não expor um botão sem host suportado.

Os gates de entrada física, OAuth, acessibilidade, DPI e uso por agentes continuam os da
especificação. As tentativas recentes de entrada estão em `input-gate.md`; elas não aprovam
a pane completa nem autorizam considerar a escolha do motor encerrada.
