# Paridade visual da pane de navegador

Compara a pane de navegador nativa do Kikito Terminal com o artboard `Navegador-Manual.dc.html` (1280x800),
ignorando apenas o retângulo da página web (conteúdo do WebView2, fora do tema Kikito).

## Ordem de execução

Pré-requisitos: build de `target/debug/warp-oss.exe` concluído, Node 24, Chrome em
`C:/Program Files/Google/Chrome/Application/chrome.exe` (fixo em `cdp.mjs`), Python com `numpy` e `Pillow`, e rede
(o `support.js` baixa React de `cdn.jsdelivr.net` e o artboard usa Roboto do Google Fonts).

1. **Referência** — sobe um servidor HTTP local embutido, abre o artboard em Chrome headless 1280x800 e salva o PNG:

   ```powershell
   node ref_browser.mjs <out_dir>
   ```

   Gera `<out_dir>/browser_ref.png` e imprime `page rect = x.. y.. w.. h..` (retângulo real da página no artboard).
   Opções: `--dir`, `--fallback`, `--port` (padrão 8767), `--artboard`, `--name`. Arquivos ausentes em `--dir`
   (como `support.js` e `kikito.css`) são servidos de `--fallback`, sem copiar nada.

2. **Nativo** — lança o app com `WARP_DATA_PROFILE=parity`, posiciona a janela em 0,0 com 1280x800 e captura:

   ```powershell
   .\native_browser.ps1 -OutDir <out_dir> -NavX <x> -NavY <y>
   ```

   Gera `<out_dir>/n_browser.png`. **Antes da captura é obrigatório abrir a pane**: clique no botão "Navegador" da
   barra de abas (`-NavX/-NavY` = centro do botão em coordenadas de tela) ou despache a ação no app. Alternativa:
   `-ManualWaitSeconds 15` e clicar à mão durante a espera. Outros parâmetros: `-Exe`, `-Tag`, `-DataProfile`,
   `-PreClicks "32,118;190,120"` (cliques anteriores, por exemplo organização e projeto), `-SettleMs`, `-Keep`
   (não encerra o app ao final).

3. **Comparação**:

   ```powershell
   python browser_compare.py <out_dir>/browser_ref.png <out_dir>/n_browser.png --save <out_dir>/browser_diff.png
   ```

   Imprime uma linha por região (`rail`, `sidebar`, `topbar`, `grupos`, `abas`, `endereco`) e `TOTAL`, no formato do
   `compare.py` (`nome   NN.N%   mean|diff|=N.NN`), seguido da linha `GATE`.

## Gate de 98%

O `TOTAL` é a fração de pixels fora da máscara cujos três canais RGB diferem em no máximo `--tol` (padrão 10). A
entrega só passa com `TOTAL >= 98%` (`--gate`, padrão 98). O script sai com código 0 quando passa, 1 quando falha e
2 quando as imagens têm tamanhos diferentes ou a máscara é inválida.

A máscara padrão é `x >= 313`, `y >= 139` até as bordas direita e inferior (64 + 248 de rail e sidebar; 34 de
topbar; 30 + 34 + 40 de grupos, abas e endereço). Ajuste com `--page-x`, `--page-y`, `--page-w`, `--page-h`.

## Dúvidas em aberto

- **Origem da máscara (313/139 ou 312/138)**: o `kikito.css` usa `box-sizing: border-box`, então pelas contas a
  página começaria em `x = 312`, `y = 138`. Com o padrão 313/139 sobram uma coluna e uma linha de 1 px da página
  fora da máscara (cerca de 0,4% dos pixels avaliados). Confira o `page rect` impresso pelo `ref_browser.mjs` e
  passe os valores reais se forem diferentes.
- **Menu e tooltip do artboard**: a referência mostra o menu do navegador aberto (`top: 156`) e a tooltip
  "Recarregar" (`top: 178`). Ambos caem dentro da máscara e não são avaliados; o botão de menu aparece no estado
  ligado (`on`) e o campo de endereço em foco, e esses dois ficam fora da máscara. Não está definido se o nativo
  deve ser capturado nesse mesmo estado.
- **Posição do botão "Navegador"**: a janela ainda não existe, então `-NavX/-NavY` não têm valor padrão. Também não
  sei qual ação despachar nem se há atalho de teclado.
- **Dados do perfil `parity`**: o artboard mostra a organização "parity" com os projetos "fixture" e "admin-panel",
  a aba "pwsh · api" e três abas de navegador. Os `seed*.py` existentes criam outros dados (Keener/keener-api);
  `seed_browser.py` cobre a parte persistida deste cenário (organização, os dois projetos e a sessão manual com
  três abas); rode com o app fechado: `python seed_browser.py --mkdirs` (`--dry-run` só imprime). Continuam fora
  do seed: a aba de terminal "pwsh · api", o repositório git com branch `main`, o grupo de agente e o estado de
  interação (menu aberto, foco). As coordenadas de `-PreClicks` dependem desse cenário.
- **Pasta do harness**: os scripts existentes apontam para uma cópia em scratchpad
  (`...\594f3941-...\scratchpad\harness`). Os novos usam a própria pasta (`$PSScriptRoot`, `./cdp.mjs`) e recebem a
  pasta de saída por parâmetro.
- **Servidor HTTP**: os `ref_*.mjs` existentes assumem um servidor já rodando em 8765/8766 e o harness não tem
  script para subi-lo; por isso o `ref_browser.mjs` embute o próprio servidor (porta 8767, CDP na 9334).
- **Detecção do render**: o `ref_browser.mjs` espera um elemento `.kt` de 1280x800 (procurando também em shadow
  roots). Não validei contra o runtime; se não detectar, avisa, captura mesmo assim e sai com código 1.
- **Captura do WebView2**: usei `CopyFromScreen` como a ação `shot` do `native.ps1`. Não sei se o `PrintWindow`
  (`pshot`) capturaria a superfície do WebView2; como a página é mascarada, isso só importa para o diff salvo.
- **Classe da janela**: reaproveitei o filtro `"Window Class"` do `native.ps1` para achar a janela principal;
  falta confirmar que a janela filha do WebView2 não muda isso.
