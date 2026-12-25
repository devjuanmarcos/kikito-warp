# lexmount/moli

| Campo | Valor |
|---|---|
| Área | navegador |
| Estrelas | 25568 em 2026-12-25 |
| Último push | 2026-12-25 |
| Licença | Apache-2.0 (há também arquivo MIT) · pode adaptar código |
| Stack | Rust, V8, Stylo (CSS do Servo), Taffy e Parley; sem Chromium |
| Windows | sim: a versão v1.1.36 publica `moli-x86_64-pc-windows-msvc.zip`, de 47 MB |

## O que é
Motor de navegador leve, sem janela, que fala CDP. É o melhor candidato entre os três motores leves do lote para ser um segundo navegador de testes no Windows, com limites claros.

## Como funciona
`moli serve` abre a porta CDP. Por padrão a geometria é simulada: não há leiaute nem pintura. Com `--layout`, o leiaute é calculado quando alguém pede posição, clique ou imagem. `--resource` busca também imagens e fontes. A captura parte do DOM atual e é pintada na CPU (`moli-renderer-v8/src/runtime/page_screenshot.rs`). Os alvos ficam em `moli-protocol/src/domains/target.rs` e a troca de tamanho em `moli-protocol/src/domains/emulation/device.rs`.

## Os três motores leves, lado a lado

| | moli | obscura | lightpanda |
|---|---|---|---|
| Binário para Windows | x64 e ARM64 | x64, 73 MB | não; só WSL2 |
| Prova | `.github/workflows/release.yml` | `h4ckf0r0day/obscura/.github/workflows/windows-package.yml` | `.github/workflows/release.yml` só tem Linux e macOS |
| Captura de tela | com `--layout` | sim, na variante padrão | desenho próprio, "só texto" no README |
| Licença | Apache-2.0 | Apache-2.0 | AGPL-3.0 |
| Páginas úteis em 192, segundo o moli | 53,6% | 29,7% | 44,3% |

O Chrome sem janela marcou 52,6% no mesmo teste, que inclui bloqueio a robôs. No teste de automação do próprio moli, a diferença aparece: 81,9% contra 99,8% do Chrome.

**Conclusão:** nenhum substitui o WebView2 na conferência visual. O moli serve como segundo navegador opcional para teste de fluxo, leitura e fumaça em paralelo. O obscura é reserva. O lightpanda está fora no Windows.

## O que aproveitar no Kikito

### Segundo navegador opcional
- **O que a pessoa ganha:** dezenas de verificações simples sem abrir dezenas de páginas pesadas.
- **Como fizeram:** CDP comum em `moli serve`. `moli-protocol/src/domains/target.rs`
- **Detalhe que importa:** o Kikito já aceita outro Chromium por porta. O teste mínimo é apontar para o moli com `--layout --resource` e comparar com o WebView2 em um projeto nosso, antes de qualquer integração.

### Só pagar pelo que foi pedido
- **O que a pessoa ganha:** ler texto fica mais rápido que fotografar.
- **Como fizeram:** leitura vem do estado do documento e não dispara leiaute; imagem dispara. `moli-renderer-v8/src/runtime/page_screenshot.rs`
- **Detalhe que importa:** no Kikito, a leitura de aba suspensa ainda precisa acordá-la, mas não precisa de quadro pintado.

### Recusar em vez de fingir
- **O que a pessoa ganha:** erro claro quando o motor não sabe fazer algo.
- **Como fizeram:** caminho CDP sem suporte devolve erro explícito, segundo o README.
- **Detalhe que importa:** com geometria simulada, um clique por posição pode parecer certo e não provar nada. Se integrarmos, `--layout` tem de ser obrigatório, e a resposta deve dizer qual motor respondeu.

### Pular quadro repetido
- **O que a pessoa ganha:** acompanhar várias abas sem gastar CPU com imagem igual.
- **Como fizeram:** uma identidade do estado visual evita refazer o quadro. `moli-renderer-v8/src/runtime/page_screenshot.rs`
- **Detalhe que importa:** a ideia serve às miniaturas de abas de agente.

## Ressalvas
- Os números de desempenho são do próprio projeto e não foram repetidos. O teste de 192 páginas usa critério deles.
- Nada foi baixado nem executado. A prova do Windows é o pacote publicado e o arquivo que o gera; o funcionamento em nossos projetos é (não confirmado).
- No Windows, o trabalho que vi em `.github/workflows/ci.yml` cobre armazenamento e certificados, não leiaute nem captura.
- O README avisa: sem janela, sem compositor de GPU, sem igualdade de pixels com o Chrome e sem canvas, WebGL ou vídeo de alta fidelidade.
- O obscura declara limites em trabalhadores de serviço, mídia, edição rica e gravação de vídeo (`h4ckf0r0day/obscura/docs/Use-with-Playwright.md`), e módulo demorado como o do Vite tem teto de 3 s ajustável.
- O obscura também vende disfarce contra detecção de robôs; não ligar essa variante.
