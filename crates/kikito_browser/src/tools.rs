//! Tool catalog of the Kikito MCP server.

use serde_json::{Value, json};

use crate::turns::Needs;
use crate::{
    api, api_edit, api_run, arguments, browser, database, designs, docker, environments, guide,
    kikito, many, pull_requests, update,
};

pub const INSTRUCTIONS: &str = "Kikito Terminal: navegador, ambientes, API, Docker e designs do \
projeto aberto. Em dúvida, chame kikito_guia: sem parâmetros, o índice; com topico, o passo a passo \
da área. Por onde começar: página web, browser_open (abre em \
segundo plano, sem tirar o usuário de onde está) e depois browser_read; subir o projeto (banco, \
API, front), ambientes_list e ambientes_start, em vez de rodar cada serviço à mão; pôr as rotas do \
projeto na aba API (o Postman ou Insomnia do Kikito), api_save com todas de uma vez, ou api_import, e \
testar, api_run, sem escrever arquivos em .kikito/api à mão; criar ou mudar \
uma tela, designs_list, que diz qual design system seguir; dados do banco, banco_list; pull requests, pr_list; containers, docker_ps; abas, painéis e \
arquivos do Kikito, kikito_actions. O que apaga ou fecha algo pede confirm: true: confirme com o \
usuário antes. Git, arquivos e comandos comuns ficam no seu próprio shell.";

/// Output beyond this many characters is cut, keeping the end (where logs and errors are).
pub(crate) const MAX_OUTPUT_CHARS: usize = 60_000;

pub type ToolResult = Result<String, String>;
pub type RichResult = Result<Vec<Content>, String>;

/// One item of a tool result.
#[derive(Debug)]
pub enum Content {
    Text(String),
    Image { data: String, mime: &'static str },
}

enum Runner {
    Text(fn(&Value) -> ToolResult),
    Rich(fn(&Value) -> RichResult),
}

struct Tool {
    name: &'static str,
    description: &'static str,
    input_schema: fn() -> Value,
    run: Runner,
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "kikito_guia",
        description: "Guia de uso deste servidor, por área, com passo a passo, exemplos e o que \
                      fazer nos erros. Use na primeira vez que for mexer em uma área. Exemplo: \
                      {\"topico\":\"navegador\"}",
        input_schema: guide::schema,
        run: Runner::Text(guide::read),
    },
    Tool {
        name: "kikito_status",
        description: "Lista os Kikitos abertos (instance_id, versão, PID). Use quando houver \
                      mais de um aberto ou para saber se o controle local está ativo. Exemplo: \
                      {}",
        input_schema: no_arguments,
        run: Runner::Text(kikito::status),
    },
    Tool {
        name: "kikito_actions",
        description: "Lista as ações de kikito_action com o alvo e o formato dos parâmetros. Use \
                      antes de kikito_action. Exemplo: {\"filter\":\"tab\"}. Guia: \
                      kikito_guia({\"topico\":\"kikito\"}).",
        input_schema: kikito::actions_schema,
        run: Runner::Text(kikito::actions),
    },
    Tool {
        name: "kikito_action",
        description: "Executa uma ação no Kikito aberto: abas, painéis, projetos, tema, \
                      configurações, abrir um arquivo, deixar um texto na linha do terminal. \
                      Exemplo: \
                      {\"action\":\"file.open\",\"params\":{\"path\":\"C:/projeto/a.rs\",\"line\":10}}. Veja \
                      os nomes em kikito_actions.",
        input_schema: kikito::action_schema,
        run: Runner::Text(kikito::action),
    },
    Tool {
        name: "browser_status",
        description: "Lista as páginas abertas no navegador do Kikito e qual é a sua página \
                      atual. Use para achar o target_id de uma aba. As abas do usuário também \
                      aparecem: só aja nelas se ele pediu. Exemplo: {}",
        input_schema: browser::status_schema,
        run: Runner::Text(browser::status),
    },
    Tool {
        name: "browser_open",
        description: "Abre uma aba nova no navegador do projeto e a torna a página atual. Comece \
                      por aqui para ver ou testar uma página. A aba fica em segundo plano, sem \
                      tirar o usuário de onde está. Com test, abre num navegador sem janela, para \
                      testes. Exemplo: {\"url\":\"localhost:3000\"}. \
                      Guia: kikito_guia({\"topico\":\"navegador\"}).",
        input_schema: browser::open_schema,
        run: Runner::Text(browser::open),
    },
    Tool {
        name: "browser_navigate",
        description: "Leva a página atual a outro endereço, ou volta, avança e recarrega. Espera \
                      carregar. Exemplo: {\"url\":\"reload\"}",
        input_schema: browser::navigate_schema,
        run: Runner::Text(browser::navigate),
    },
    Tool {
        name: "browser_read",
        description: "Lê a página: texto visível e elementos interativos numerados (ref) para \
                      browser_click, browser_type e browser_upload. Use depois de abrir a página \
                      e quando a resposta de uma ação não bastar. Exemplo: {\"query\":\"salvar\"}",
        input_schema: browser::read_schema,
        run: Runner::Text(browser::read),
    },
    Tool {
        name: "browser_click",
        description: "Clica em um elemento com o mouse de verdade e diz em changed o que mudou na \
                      página. Com action, passa o mouse, dá dois cliques ou usa o botão direito. \
                      Exemplo: {\"ref\":4}",
        input_schema: browser::click_schema,
        run: Runner::Text(browser::click),
    },
    Tool {
        name: "browser_type",
        description: "Preenche um campo e confere o valor: texto, data (2026-12-24), hora, cor \
                      ou a opção de uma lista. Exemplo: {\"ref\":2,\"text\":\"Ana\",\"submit\":true}",
        input_schema: browser::type_schema,
        run: Runner::Text(browser::type_text),
    },
    Tool {
        name: "browser_upload",
        description: "Escolhe arquivos em um campo de envio da página, sem abrir a janela do \
                      Windows. Sem ref nem selector, usa o único campo de arquivo da página. \
                      Exemplo: {\"files\":[\"C:/pasta/foto.png\"]}",
        input_schema: browser::upload_schema,
        run: Runner::Text(browser::upload),
    },
    Tool {
        name: "browser_press",
        description: "Aperta uma tecla ou atalho na página e confirma que ela chegou. Exemplo: \
                      {\"key\":\"Control+k\"} ou {\"key\":\"Escape\"}. Para escrever em um campo, use \
                      browser_type.",
        input_schema: browser::press_schema,
        run: Runner::Text(browser::press),
    },
    Tool {
        name: "browser_eval",
        description: "Executa JavaScript na página e devolve o valor em JSON. Use quando as \
                      outras ferramentas não bastam, como ler o localStorage ou rolar uma lista. \
                      Exemplo: {\"expression\":\"document.title\"}",
        input_schema: browser::eval_schema,
        run: Runner::Text(browser::eval),
    },
    Tool {
        name: "browser_resize",
        description: "Muda o tamanho de tela, o tema ou o user agent da página. Vale para as \
                      próximas chamadas, até reset. Use para testar o layout responsivo. Exemplo: \
                      {\"device\":\"celular\",\"theme\":\"dark\"}",
        input_schema: browser::resize_schema,
        run: Runner::Text(browser::resize),
    },
    Tool {
        name: "browser_show",
        description: "Mostra a aba ao usuário, trazendo-a para a frente. Tira-o do que está \
                      fazendo: use só se ele pediu para ver, ou para ele entrar com a senha. \
                      Exemplo: {}",
        input_schema: browser::page_schema,
        run: Runner::Text(browser::show),
    },
    Tool {
        name: "browser_batch",
        description: "Executa várias ferramentas browser_* em ordem, numa chamada só, e para no \
                      primeiro erro. Com urls, roda os mesmos passos em até 200 endereços ao mesmo \
                      tempo e resume o resultado. Use quando já sabe os próximos passos. Exemplo: \
                      {\"steps\":[{\"tool\":\"browser_type\",\"arguments\":{\"label\":\"E-mail\",\"text\":\"a@b.c\"}},{\"tool\":\"browser_click\",\"arguments\":{\"label\":\"Entrar\"}}]}",
        input_schema: batch_schema,
        run: Runner::Rich(batch),
    },
    Tool {
        name: "browser_cdp",
        description: "Envia um comando do Chrome DevTools Protocol à página. Use para o que as \
                      outras não fazem: rede lenta, localização, fuso, PDF, desempenho. O que \
                      ele configurar dura entre as chamadas. Exemplo: \
                      {\"method\":\"Emulation.setTimezoneOverride\",\"params\":{\"timezoneId\":\"America/Sao_Paulo\"}}",
        input_schema: browser::cdp_schema,
        run: Runner::Text(browser::cdp),
    },
    Tool {
        name: "browser_screenshot",
        description: "Imagem da página atual (PNG), sem trazer a aba para a frente. Pode capturar \
                      a página inteira, um elemento ou uma imagem por largura de tela. Exemplo: \
                      {\"widths\":[390,768,1280]}",
        input_schema: browser::screenshot_schema,
        run: Runner::Rich(browser::screenshot),
    },
    Tool {
        name: "browser_playwright",
        description: "Endereço para um script do Playwright (chromium.connectOverCDP) usar este \
                      navegador, vendo só as suas abas. Use para fluxos longos ou muitas abas ao \
                      mesmo tempo. Devolve o endereço e um exemplo. Exemplo: {}",
        input_schema: browser::status_schema,
        run: Runner::Text(browser::playwright),
    },
    Tool {
        name: "browser_console",
        description: "Mensagens do console, exceções JavaScript e avisos da página. Use quando \
                      algo não funciona na tela. Exemplo: {\"only_errors\":true}",
        input_schema: browser::console_schema,
        run: Runner::Text(browser::console),
    },
    Tool {
        name: "browser_network",
        description: "Requisições da página: método, URL, status, tempo e falhas. Com id, mostra \
                      cabeçalhos, corpo enviado e resposta de uma delas. Exemplo: \
                      {\"filter\":\"/api/\",\"only_failed\":true}",
        input_schema: browser::network_schema,
        run: Runner::Text(browser::network),
    },
    Tool {
        name: "browser_close",
        description: "Fecha a sua aba atual do navegador (ou a de target_id). Com all, fecha todas \
                      as que você abriu. Use ao terminar. Exemplo: {\"all\":true}",
        input_schema: browser::close_schema,
        run: Runner::Text(browser::close),
    },
    Tool {
        name: "browser_wait",
        description: "Espera um texto, seletor ou endereço aparecer, ou sumir com gone. Sem \
                      condição, espera a página carregar. Use no lugar de pausas fixas. Exemplo: \
                      {\"text\":\"Salvo com sucesso\"}",
        input_schema: browser::wait_schema,
        run: Runner::Text(browser::wait),
    },
    Tool {
        name: "kikito_update_check",
        description: "Compara a versão instalada do Kikito com a última publicada e mostra as \
                      novidades. Só consulta. Exemplo: {}",
        input_schema: update::check_schema,
        run: Runner::Text(update::check),
    },
    Tool {
        name: "kikito_update",
        description: "Atualiza o Kikito: baixa a última versão, confere o SHA-256 e instala. \
                      Fecha todos os terminais e agentes abertos nele, inclusive você. Peça ao \
                      usuário antes. Exemplo: {\"confirm\":true}",
        input_schema: update::update_schema,
        run: Runner::Text(update::update),
    },
    Tool {
        name: "api_list",
        description: "Mostra as coleções da aba API do projeto: pastas, requisições (key, rota e \
                      nome), ambientes e variáveis. Comece por aqui; para criar ou alterar, use \
                      api_save. Valores de segredos não aparecem.",
        input_schema: api::list_schema,
        run: Runner::Text(api::list),
    },
    Tool {
        name: "api_read",
        description: "Lê uma requisição salva por inteiro, em YAML: {\"request\": \"GET \
                      /clientes/{id}\"}. Com path lê outro arquivo de .kikito/api. Só leitura: para \
                      criar ou alterar, use api_save, sem copiar este formato.",
        input_schema: api::read_schema,
        run: Runner::Text(api::read),
    },
    Tool {
        name: "api_save",
        description: "Cria ou altera, em uma só chamada, a coleção, as pastas, muitas requisições, \
                      ambientes e variáveis da aba API. Repetir a chamada atualiza sem duplicar (a \
                      rota identifica a requisição). Exemplo: {\"requests\": [{\"folder\": \
                      \"Clientes\", \"name\": \"Criar cliente\", \"method\": \"POST\", \"url\": \
                      \"/clientes\", \"body\": {\"nome\": \"Ana\"}}], \"environments\": [{\"name\": \
                      \"Base\", \"variables\": [{\"name\": \"baseUrl\", \"value\": \"http://localhost:5000\"}]}]}. Senhas e \
                      tokens literais viram variáveis secretas, fora do git. Leia antes: \
                      kikito_guia({\"topico\":\"api\"}).",
        input_schema: api_edit::save_schema,
        run: Runner::Text(api_edit::save),
    },
    Tool {
        name: "api_import",
        description: "Importa para a aba API um OpenAPI 3, Swagger 2 (JSON ou YAML), uma coleção \
                      do Postman v2.1 ou uma exportação do Insomnia (v4 JSON ou v5 YAML), de um \
                      arquivo ou URL: {\"url\": \
                      \"http://localhost:5000/swagger/v1/swagger.json\"}. No que já existe, só \
                      preenche o que está vazio.",
        input_schema: api_edit::import_schema,
        run: Runner::Text(api_edit::import),
    },
    Tool {
        name: "api_move",
        description: "Move ou renomeia uma requisição, uma pasta ou a coleção na aba API: \
                      {\"request\": \"GET /clientes\", \"to_folder\": \"Cadastros/Clientes\"} ou \
                      {\"folder\": \"Clientes\", \"new_name\": \"Pessoas\"}.",
        input_schema: api_edit::move_schema,
        run: Runner::Text(api_edit::relocate),
    },
    Tool {
        name: "api_delete",
        description: "Exclui da aba API requisições, pastas, ambientes, variáveis ou a coleção \
                      inteira. Sem confirm: true só lista o que seria excluído; confirme com o \
                      usuário antes. Os arquivos ficam em .kikito/api/.local/lixeira.",
        input_schema: api_edit::delete_schema,
        run: Runner::Text(api_edit::delete),
    },
    Tool {
        name: "api_run",
        description: "Executa uma requisição salva na aba API com o ambiente e as variáveis \
                      resolvidos, avalia as asserções e guarda as variáveis encadeadas (como o token \
                      do login): {\"request\": \"GET /clientes/{id}\", \"environment\": \"Local\", \
                      \"variables\": {\"id\": 1}}. Guarda cookies, usa o login OAuth2 da aba e, em \
                      uma requisição WS, conecta, envia messages e devolve a conversa. Envia de \
                      verdade: rotas que gravam ou apagam só \
                      com o acordo do usuário.",
        input_schema: api_run::schema,
        run: Runner::Text(api_run::run),
    },
    Tool {
        name: "http_request",
        description: "Envia uma requisição HTTP avulsa e devolve status, cabeçalhos e corpo. Para uma \
                      requisição salva na aba API, use api_run.",
        input_schema: api::request_schema,
        run: Runner::Text(api::request),
    },
    Tool {
        name: "designs_list",
        description: "Artefatos e design systems do Claude ligados ao projeto e qual é o \
                      principal. Use antes de criar ou mudar uma tela. Exemplo: {} ou \
                      {\"search\":\"loja\"} para procurar na conta. Guia: \
                      kikito_guia({\"topico\":\"designs\"}).",
        input_schema: designs::list_schema,
        run: Runner::Text(designs::list),
    },
    Tool {
        name: "designs_sync",
        description: "Entrega ao Kikito a lista de artefatos da conta do usuário, que você \
                      obteve com a sua ferramenta de artefatos. Não liga nada ao projeto. \
                      Exemplo: {\"artifacts\":[{\"url\":\"https://claude.ai/…\",\"title\":\"Sistema \
                      Loja\",\"type\":\"Design System\"}]}",
        input_schema: designs::sync_schema,
        run: Runner::Text(designs::sync),
    },
    Tool {
        name: "designs_link",
        description: "Liga artefatos ao projeto (.kikito/designs.json) e, com main, define o \
                      design system principal. Exemplo: \
                      {\"artifacts\":[{\"url\":\"https://claude.ai/…\"}],\"main\":\"https://claude.ai/…\"}",
        input_schema: designs::link_schema,
        run: Runner::Text(designs::link),
    },
    Tool {
        name: "designs_unlink",
        description: "Tira artefatos do projeto. Eles continuam na conta do usuário. Exemplo: \
                      {\"urls\":[\"https://claude.ai/…\"]}",
        input_schema: designs::unlink_schema,
        run: Runner::Text(designs::unlink),
    },
    Tool {
        name: "ambientes_list",
        description: "Ambientes salvos no projeto (.kikito/ambientes.yaml): serviços, ordem, \
                      portas, instruções e se o usuário já confiou nos comandos. Comece por aqui \
                      para subir o projeto. Exemplo: {}. Guia: \
                      kikito_guia({\"topico\":\"ambientes\"}).",
        input_schema: environments::project_schema,
        run: Runner::Text(environments::list),
    },
    Tool {
        name: "ambientes_detect",
        description: "Procura no projeto o que dá para iniciar (Docker Compose, package.json e \
                      outros), com portas e dependências sugeridas. Use antes de ambientes_save. \
                      Não salva nada. Exemplo: {}",
        input_schema: environments::project_schema,
        run: Runner::Text(environments::find),
    },
    Tool {
        name: "ambientes_save",
        description: "Salva um ambiente completo no projeto, no lugar do que tiver o mesmo nome. \
                      Não inicia nada. Exemplo: \
                      {\"environment\":{\"nome\":\"Dev\",\"servicos\":[{\"nome\":\"API\",\"comando\":\"npm run \
                      dev\",\"porta\":4000,\"pronto\":\"/health\"}]}}",
        input_schema: environments::save_schema,
        run: Runner::Text(environments::save),
    },
    Tool {
        name: "ambientes_status",
        description: "Estado dos ambientes no Kikito aberto: cada serviço, porta, endereço e \
                      erro. Com wait_secs, espera o usuário confiar e terminar de iniciar. Exemplo: \
                      {\"name\":\"Dev\",\"wait_secs\":60}",
        input_schema: environments::status_schema,
        run: Runner::Text(environments::status),
    },
    Tool {
        name: "ambientes_start",
        description: "Inicia um ambiente na ordem certa, cada serviço em um terminal dentro da \
                      tela do ambiente (painel Ambientes). Se o usuário ainda não confiou nos \
                      comandos, abre o painel para ele conferir. Exemplo: \
                      {\"name\":\"Dev\",\"wait_secs\":120}",
        input_schema: environments::start_schema,
        run: Runner::Text(environments::start),
    },
    Tool {
        name: "ambientes_stop",
        description: "Para um ambiente iniciado no Kikito. O que outro ambiente ainda usa \
                      continua rodando. Exemplo: {\"name\":\"Dev\"}",
        input_schema: environments::run_schema,
        run: Runner::Text(environments::stop),
    },
    Tool {
        name: "ambientes_logs",
        description: "Fim da saída de um serviço iniciado pelos ambientes. Use quando ele falha ou \
                      demora a ficar pronto. Sem service, junta todos por horário, para ver o que \
                      cada um fez na mesma hora. Exemplo: \
                      {\"name\":\"Dev\",\"service\":\"API\",\"tail\":80}",
        input_schema: environments::logs_schema,
        run: Runner::Text(environments::logs),
    },
    Tool {
        name: "ambientes_restart",
        description: "Roda de novo um serviço de um ambiente já iniciado, sem mexer nos outros. \
                      Use depois de corrigir a causa de uma falha. Exemplo: \
                      {\"name\":\"Dev\",\"service\":\"API\"}",
        input_schema: environments::restart_schema,
        run: Runner::Text(environments::restart),
    },
    Tool {
        name: "ambientes_remove",
        description: "Apaga um ambiente parado de .kikito/ambientes.yaml. Não apaga containers nem \
                      dados. Confirme com o usuário antes. Exemplo: \
                      {\"name\":\"Dev\",\"confirm\":true}",
        input_schema: environments::remove_schema,
        run: Runner::Text(environments::remove),
    },
    Tool {
        name: "banco_list",
        description: "Lista as conexões de Postgres e MySQL dos arquivos .env do projeto e quais o \
                      usuário liberou para agentes. A senha nunca aparece. Exemplo: {}. Guia: \
                      kikito_guia({\"topico\":\"banco\"}).",
        input_schema: database::list_schema,
        run: Runner::Text(database::list),
    },
    Tool {
        name: "banco_tables",
        description: "Lista as tabelas e visões do banco, ou as colunas de uma tabela. Use antes \
                      de escrever uma consulta. Exemplo: {\"tabela\":\"public.pedidos\"}",
        input_schema: database::tables_schema,
        run: Runner::Text(database::tables),
    },
    Tool {
        name: "banco_query",
        description: "Consulta o banco do projeto, só leitura: um SELECT, SHOW ou EXPLAIN por \
                      vez, com limite de linhas e de tempo. O que grava é recusado. Exemplo: \
                      {\"sql\":\"SELECT id, total FROM pedidos ORDER BY id DESC\",\"limit\":20}",
        input_schema: database::query_schema,
        run: Runner::Text(database::query),
    },
    Tool {
        name: "pr_list",
        description: "Lista os pull requests abertos nos repositórios do projeto e os vinculados a \
                      ele: situação, CI, revisão e link. Exemplo: {}. Guia: \
                      kikito_guia({\"topico\":\"pull_requests\"}).",
        input_schema: pull_requests::list_schema,
        run: Runner::Text(pull_requests::list),
    },
    Tool {
        name: "pr_read",
        description: "Lê um pull request do GitHub: checks que falharam, conversas sem resolver, \
                      comentários, revisões e arquivos. Exemplo: \
                      {\"url\":\"https://github.com/dono/repositorio/pull/12\"}",
        input_schema: pull_requests::read_schema,
        run: Runner::Text(pull_requests::read),
    },
    Tool {
        name: "pr_link",
        description: "Vincula um pull request ao projeto, para o usuário acompanhar no painel Pull \
                      requests. Use ao abrir um. Exemplo: \
                      {\"url\":\"https://github.com/dono/repositorio/pull/12\"}",
        input_schema: pull_requests::link_schema,
        run: Runner::Text(pull_requests::link),
    },
    Tool {
        name: "pr_unlink",
        description: "Tira um pull request dos vinculados ao projeto, sem mudar nada no GitHub. \
                      Exemplo: {\"url\":\"https://github.com/dono/repositorio/pull/12\"}",
        input_schema: pull_requests::link_schema,
        run: Runner::Text(pull_requests::unlink),
    },
    Tool {
        name: "docker_ps",
        description: "Lista os containers: nome, imagem, estado, portas e projeto do Compose. \
                      Use para achar o nome certo. Exemplo: {\"filter\":\"api\"}. Guia: \
                      kikito_guia({\"topico\":\"docker\"}).",
        input_schema: docker::ps_schema,
        run: Runner::Text(docker::ps),
    },
    Tool {
        name: "docker_logs",
        description: "Logs recentes de um container, na ordem em que saíram. Use para saber por \
                      que ele caiu. Exemplo: {\"container\":\"api\",\"tail\":100,\"contains\":\"error\"}",
        input_schema: docker::logs_schema,
        run: Runner::Text(docker::logs),
    },
    Tool {
        name: "docker_control",
        description: "Inicia, para, reinicia, pausa, retoma ou remove um container. Remover \
                      exige confirm: true e o container parado. Exemplo: \
                      {\"container\":\"api\",\"operation\":\"restart\"}",
        input_schema: docker::control_schema,
        run: Runner::Text(docker::control),
    },
    Tool {
        name: "docker_inspect",
        description: "Configuração de um container, imagem, volume ou rede. Com path, só uma \
                      parte. A saída completa pode trazer senhas das variáveis. Exemplo: \
                      {\"container\":\"api\",\"path\":\"NetworkSettings.Ports\"}",
        input_schema: docker::inspect_schema,
        run: Runner::Text(docker::inspect),
    },
    Tool {
        name: "docker_stats",
        description: "CPU, memória, rede e disco dos containers em execução, ou de um só. \
                      Exemplo: {\"container\":\"api\"}",
        input_schema: docker::stats_schema,
        run: Runner::Text(docker::stats),
    },
    Tool {
        name: "docker_exec",
        description: "Executa um comando dentro de um container em execução, sem terminal \
                      interativo. O comando é uma lista. Exemplo: \
                      {\"container\":\"db\",\"command\":[\"psql\",\"-U\",\"postgres\",\"-c\",\"select 1\"]}",
        input_schema: docker::exec_schema,
        run: Runner::Text(docker::exec),
    },
    Tool {
        name: "docker_images",
        description: "Lista as imagens Docker desta máquina, com tamanho e idade. Exemplo: {}",
        input_schema: no_arguments,
        run: Runner::Text(docker::images),
    },
];

pub fn definitions() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": schema(tool),
                "annotations": annotations(tool.name),
            })
        })
        .collect()
}

/// The tool's schema, closed to parameters it does not declare.
fn schema(tool: &Tool) -> Value {
    let mut schema = (tool.input_schema)();
    schema["additionalProperties"] = json!(false);
    schema
}

/// Tools that only look, so clients may run them without asking.
const READ_ONLY: &[&str] = &[
    "kikito_guia",
    "kikito_status",
    "kikito_actions",
    "kikito_update_check",
    "browser_status",
    "browser_read",
    "browser_console",
    "browser_network",
    "browser_screenshot",
    "browser_wait",
    "api_list",
    "api_read",
    "designs_list",
    "ambientes_list",
    "ambientes_detect",
    "ambientes_status",
    "ambientes_logs",
    "banco_list",
    "banco_tables",
    "banco_query",
    "pr_list",
    "pr_read",
    "docker_ps",
    "docker_logs",
    "docker_inspect",
    "docker_stats",
    "docker_images",
];

/// Tools that can lose something the user has.
const DESTRUCTIVE: &[&str] = &[
    "kikito_update",
    "ambientes_remove",
    "docker_control",
    "docker_exec",
    "browser_eval",
    "browser_cdp",
    "browser_batch",
    "http_request",
    "api_delete",
    "api_run",
];

fn annotations(name: &str) -> Value {
    if READ_ONLY.contains(&name) {
        json!({ "readOnlyHint": true })
    } else {
        json!({ "readOnlyHint": false, "destructiveHint": DESTRUCTIVE.contains(&name) })
    }
}

/// Runs `name`, or returns `None` when no tool has that name.
pub fn call(name: &str, arguments: &Value) -> Option<RichResult> {
    let tool = TOOLS.iter().find(|tool| tool.name == name)?;
    Some(
        arguments::check(&schema(tool), arguments).and_then(|arguments| {
            browser::limited(name, &arguments, || match tool.run {
                Runner::Text(run) => run(&arguments).map(|text| vec![Content::Text(text)]),
                Runner::Rich(run) => run(&arguments),
            })
        }),
    )
}

/// What a call to `name` touches, for running calls side by side.
pub(crate) fn needs(name: &str, arguments: &Value) -> Needs {
    let mut needs = Needs::default();
    if name == "browser_batch" && arguments["urls"].is_array() {
        // Works only on the pages it opens.
        return needs;
    }
    if name != "browser_batch" {
        add_needs(
            &mut needs,
            name,
            string_arg(arguments, "target_id"),
            arguments,
        );
        return needs;
    }
    let page = string_arg(arguments, "target_id");
    for step in arguments["steps"].as_array().into_iter().flatten() {
        let arguments = &step["arguments"];
        let target = string_arg(arguments, "target_id").or(page);
        // Steps after an open go to the page it opened, which no other call knows yet.
        let own_page = needs.opens && string_arg(arguments, "target_id").is_none();
        let name = step["tool"].as_str().unwrap_or_default();
        if !own_page || name == "browser_close" && flag(arguments, "all") {
            add_needs(&mut needs, name, target, arguments);
        }
    }
    needs
}

fn add_needs(needs: &mut Needs, name: &str, target: Option<&str>, arguments: &Value) {
    match name {
        "browser_open" => needs.opens = true,
        "browser_status" | "browser_playwright" => {}
        "browser_close" if flag(arguments, "all") => needs.everything = true,
        name if name.starts_with("browser_") => match target {
            Some(target) => {
                needs.pages.insert(target.to_owned());
            }
            None => needs.follows = true,
        },
        _ => needs.other_tools = true,
    }
}

const MAX_STEPS: usize = 30;

fn batch_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "steps": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "tool": {
                            "type": "string",
                            "description": "Nome da ferramenta, como browser_click.",
                        },
                        "arguments": {
                            "type": "object",
                            "description": "Parâmetros dela. Padrão: {}.",
                        },
                    },
                    "required": ["tool"],
                },
                "description": "Passos em ordem, no máximo 30. Opcional com urls, para só conferir \
                                se as páginas abrem.",
            },
            "urls": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Endereços, no máximo 200. Cada um abre numa aba do navegador de \
                                testes, roda os steps e fecha. A resposta diz quantos passaram, \
                                quais falharam e em que passo.",
            },
            "parallel": {
                "type": "integer",
                "description": "Com urls, quantas abas ao mesmo tempo, de 1 a 16. Padrão: conforme \
                                o computador, até 8.",
            },
            "context": {
                "type": "string",
                "description": "Com urls, o contexto do navegador de testes, como em browser_open. \
                                Faça login nele antes para conferir páginas fechadas.",
            },
            "target_id": {
                "type": "string",
                "description": "Página dos passos que não dizem a sua. Padrão: a sua página atual \
                                ou a que um passo browser_open abrir.",
            },
        },
    })
}

fn batch(arguments: &Value) -> RichResult {
    let steps = arguments["steps"].as_array().map_or(&[][..], Vec::as_slice);
    let urls = arguments["urls"].as_array();
    if steps.is_empty() && urls.is_none() || steps.len() > MAX_STEPS {
        return Err(format!("steps aceita de 1 a {MAX_STEPS} passos"));
    }
    // A wrong name is found before the first step changes anything.
    for (index, step) in steps.iter().enumerate() {
        let name = step["tool"].as_str().unwrap_or_default();
        let known = TOOLS.iter().any(|tool| tool.name == name);
        if !known || !name.starts_with("browser_") || name == "browser_batch" {
            return Err(format!(
                "passo {}: {name:?} não é uma ferramenta aceita aqui. Use as browser_*.",
                index + 1
            ));
        }
    }
    if let Some(urls) = urls {
        return many::run(arguments, urls, steps);
    }
    match string_arg(arguments, "target_id") {
        Some(page) => browser::on_page(Some(page.to_owned()), || run_steps(steps)),
        None => run_steps(steps),
    }
}

fn run_steps(steps: &[Value]) -> RichResult {
    let mut contents = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let name = step["tool"].as_str().unwrap_or_default();
        let place = format!("Passo {} de {}, {name}", index + 1, steps.len());
        match call(name, &step["arguments"]) {
            Some(Ok(result)) => {
                contents.push(Content::Text(place));
                contents.extend(result);
            }
            Some(Err(error)) => {
                let done = texts(&contents);
                return Err(format!("{place}: {error}\n\nAntes dele:\n{done}"));
            }
            None => return Err(format!("{place}: ferramenta desconhecida")),
        }
    }
    Ok(contents)
}

pub(crate) fn texts(contents: &[Content]) -> String {
    let texts: Vec<&str> = contents
        .iter()
        .map(|content| match content {
            Content::Text(text) => text.as_str(),
            Content::Image { .. } => "(imagem)",
        })
        .collect();
    texts.join("\n")
}

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {} })
}

pub(crate) fn string_arg<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
}

pub(crate) fn flag(arguments: &Value, name: &str) -> bool {
    arguments
        .get(name)
        .and_then(Value::as_bool)
        .unwrap_or_default()
}

pub(crate) fn required_string<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    string_arg(arguments, name).ok_or_else(|| format!("parâmetro obrigatório ausente: {name}"))
}

/// Keeps the last `MAX_OUTPUT_CHARS` characters of `text`.
pub(crate) fn truncate_output(text: String) -> String {
    let count = text.chars().count();
    if count <= MAX_OUTPUT_CHARS {
        return text;
    }
    let tail: String = text.chars().skip(count - MAX_OUTPUT_CHARS).collect();
    format!(
        "[… {} caracteres omitidos]\n{tail}",
        count - MAX_OUTPUT_CHARS
    )
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
