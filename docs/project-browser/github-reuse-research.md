# Pesquisa de reaproveitamento do navegador — 01/12/2026

Objetivo: encontrar componentes e interfaces existentes que encaixem no Kikito, preservando
abas por projeto/terminal e um perfil global de cookies, autenticação e armazenamento.

Foram consultados README, arquivos de licença, manifests e trechos de implementação. Foram
inspecionadas as imagens oficiais de Magnetite e RustChrome e uma captura já existente do
Kikito. Os projetos externos não foram compilados nem instalados; as conclusões de encaixe
abaixo são avaliações de arquitetura e design, não homologação dos candidatos.

## Candidatos

| Projeto | Stack e licença declarada | Reaproveitamento mais útil | Limite para o Kikito |
| --- | --- | --- | --- |
| [Magnetite](https://github.com/magnetite-browser/magnetite) | Núcleo Rust + CEF; sidebar React/TypeScript; EUPL-1.2 | Referência de espaços, abas fixadas e navegação compacta | A interface não é WarpUI. O aplicativo hospeda suas próprias janelas e a integração exigiria adaptação. |
| [GPUI Kit](https://github.com/longbridge/gpui-kit) | Rust + GPUI; código Apache-2.0 | Controles, temas, tabs e painéis redimensionáveis | GPUI e WarpUI são frameworks distintos. Usar como referência ou portar componentes selecionados. |
| [GPUI WebView](https://github.com/longbridge/gpui-kit/tree/main/crates/webview) | Rust + Wry; Apache-2.0; experimental | Adaptador de webview integrado a uma UI nativa | O README informa que o WebView2 cobre overlays no Windows. Não resolve sozinho nossa composição. |
| [RustChrome](https://github.com/RustChrome/RustChrome) | Rust; Win32/WebView2 no Windows; MIT | Exemplos de criação do ambiente/controller e comportamento de navegador | A aparência é de navegador tradicional e o shell é Win32. Não entrega organização por projeto ou gateway de agentes. |
| [Wry](https://github.com/tauri-apps/wry) | Rust; webviews do sistema; MIT/Apache-2.0 | Biblioteca de embedding e exemplos com várias webviews em winit | Não fornece a interface completa de navegador nem nossas regras de sessão. Os motores diferem entre sistemas. |
| [cef-rs](https://github.com/tauri-apps/cef-rs) | Bindings CEF em Rust; MIT/Apache-2.0 | Alternativa de motor Chromium com targets Windows/Linux/macOS | Exige integração de renderização, entrada, distribuição e atualização do runtime. Não é um painel pronto. |
| [Kurogane](https://github.com/0x48piraj/kurogane) | Rust + CEF; MIT | Embedding com controle do event loop | O showcase usa páginas em janelas filhas; seus pixels não passam pelo wgpu. Isso não comprova overlays no nosso renderer. |
| [polybrowser](https://github.com/saeedvaziry/polybrowser) | Rust; Wry/WebView2/WebKit e CEF opcional | API de perfis, histórico e favoritos | Windows é descrito como escrito, mas nunca compilado ou executado. Licença não identificada na consulta. Não adotar como dependência agora. |
| [Echo](https://github.com/GR0SST/Echo) | Rust + GPUI + CEF | Comparação de arquitetura e organização | O LICENSE não concede modificação ou redistribuição do código/arte original. Excluído das bases de reaproveitamento. |

O [Wef](https://github.com/longbridge/wef) também foi verificado. O próprio README descreve
a abordagem CEF offscreen como experimental e informa que o produto Longbridge continuava
usando Wry. Isso não sustenta tratá-lo como integração pronta.

## Encaixe visual recomendado

Proposta de design, ainda não implementada nem validada no aplicativo:

- A organização e o projeto continuam na navegação que o Kikito já possui.
- Uma entrada **Navegador** do projeto abre o conteúdo na área central. O sistema de painéis
  existente permite colocá-lo ao lado do terminal ou ocupar a área de trabalho.
- A navegação do browser usa endereço, voltar/avançar, recarregar e lista compacta de abas.
  Ela reutiliza os tokens e controles do Kikito, evitando outra sidebar de organizações.
- Os grupos deixam explícita a sessão: uso manual, Codex de um terminal, Claude de outro.
  A ação de assumir o controle aparece junto do estado da página.
- Histórico, conta e cookies pertencem ao perfil global. Trocar projeto altera as abas
  visíveis e a sessão de automação; não troca a conta do Google ou do Facebook.

A screenshot do Magnetite é uma boa referência de hierarquia e economia de espaço, mas
copiar sua sidebar inteira duplicaria a navegação do Kikito. O RustChrome ajuda a comparar
controles familiares, enquanto o GPUI Kit é uma referência mais próxima para painéis nativos.
Essas são avaliações visuais das imagens consultadas, não resultados de um protótipo.

## Decisão de implementação sugerida

Manter o motor existente como candidato P0 e avaliar componentes selecionados antes de
trocar de stack. O Chromium/WebView2 já fornece o motor; a parte específica do Kikito é a
interface integrada, a distribuição das abas e o acesso dos agentes.

Usar Magnetite como referência de UX e GPUI Kit como referência de controles. RustChrome
é útil para comparar detalhes de WebView2. CEF/cef-rs permanece uma alternativa técnica se
os gates do motor atual exigirem outra solução. Nenhum candidato consultado demonstrou
uma biblioteca pronta com interface WarpUI, perfil global, abas por terminal e CDP limitado
à sessão. Essa conclusão se restringe aos projetos e arquivos efetivamente examinados.

Esta pesquisa inicial não incorporou código, marca ou arte desses projetos. Após autorização
explícita do usuário, começou a adaptação de código MIT do RustChrome, descrita em
[rustchrome-reuse.md](rustchrome-reuse.md), com atribuição em `third_party/RustChrome/`.
A consulta de licenças registra as declarações das fontes; não determina compatibilidade
de distribuição dos demais candidatos.

## Fontes e revisões consultadas

- Magnetite: [`5da4538`](https://github.com/magnetite-browser/magnetite/tree/5da45384852f66dfd5bde129a99e11ce3402faf2),
  [arquitetura](https://github.com/magnetite-browser/magnetite/blob/5da45384852f66dfd5bde129a99e11ce3402faf2/docs/architecture.md),
  [screenshot](https://github.com/magnetite-browser/magnetite/blob/5da45384852f66dfd5bde129a99e11ce3402faf2/docs/assets/readme/window.webp).
- GPUI Kit: [`d9e1d25`](https://github.com/longbridge/gpui-kit/tree/d9e1d259e01a794bf57d41a71dcd2b74a2417823),
  [limites do WebView](https://github.com/longbridge/gpui-kit/blob/d9e1d259e01a794bf57d41a71dcd2b74a2417823/crates/webview/README.md).
- RustChrome: [`7609154`](https://github.com/RustChrome/RustChrome/tree/7609154ac78846abf0838f3a6ac215c43f4c7332),
  [Windows screenshot](https://github.com/RustChrome/RustChrome/blob/7609154ac78846abf0838f3a6ac215c43f4c7332/docs/screenshot-windows.png).
- Kurogane: [`bc78645`](https://github.com/0x48piraj/kurogane/tree/bc786459489cb30e6dce2f84738896983278f167),
  [showcase e composição](https://github.com/kurogane-rs/kurogane-showcase).
- Echo: [LICENSE](https://github.com/GR0SST/Echo/blob/main/LICENSE).
- Evidências textuais e metadados da consulta: `target/project-browser-github-research/`.

O material do target é evidência local ignorada pelo Git. As imagens do upstream foram
apenas consultadas; não representam uma nova UI do Kikito.
