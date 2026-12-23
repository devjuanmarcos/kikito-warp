//! Tool catalog of the Kikito MCP server.

use serde_json::{Value, json};

use crate::{api, browser, designs, docker, environments, kikito, update};

pub const INSTRUCTIONS: &str = "Servidor do Kikito Terminal. Ferramentas kikito_* controlam o Kikito \
aberto (janelas, abas, painéis, entrada do terminal, tema, configurações) pelo canal de controle \
local; comece por kikito_status e kikito_actions. browser_* controlam o navegador embutido do \
Kikito (abrir, navegar, ler a página, clicar, digitar, executar JavaScript, capturar tela, console, \
rede e fechar abas); comece por browser_open (as abas do agente ficam no grupo do terminal dele) \
ou browser_status, depois browser_read. api_* leem as coleções \
de API do projeto (.kikito/api) e enviam requisições HTTP. designs_* guardam os artefatos e design systems do Claude vinculados ao projeto: \
antes de criar ou mudar uma tela, veja em designs_list qual é o design system principal; para \
atualizar a lista, liste os artefatos da conta com a sua própria ferramenta de artefatos e envie-os \
a designs_sync. ambientes_* montam, iniciam e param os ambientes de desenvolvimento do projeto \
(banco, API e front na ordem certa, salvos em .kikito/ambientes.yaml): prefira ambientes_start a \
rodar cada serviço à mão, e acompanhe com ambientes_status. docker_* consultam e operam containers Docker locais. kikito_update_check e kikito_update \
verificam e instalam novas versões do Kikito.";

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
        name: "kikito_status",
        description: "Lista as instâncias do Kikito Terminal em execução com controle local ativo \
                      (id, versão, PID, início).",
        input_schema: no_arguments,
        run: Runner::Text(kikito::status),
    },
    Tool {
        name: "kikito_actions",
        description: "Lista as ações de controle local aceitas pelo Kikito, com o alvo e os \
                      parâmetros de cada uma. Use os nomes com kikito_action.",
        input_schema: instance_only,
        run: Runner::Text(kikito::actions),
    },
    Tool {
        name: "kikito_action",
        description: "Executa uma ação de controle local no Kikito, por exemplo tab.list, \
                      pane.list, session.list, app.active, tab.create, tab.activate, \
                      input.insert ({\"text\": \"...\"}), pane.split, theme.set, setting.get.",
        input_schema: kikito::action_schema,
        run: Runner::Text(kikito::action),
    },
    Tool {
        name: "browser_status",
        description: "Lista as páginas abertas no navegador embutido do Kikito (target_id, \
                      título, URL) e qual é a página atual do agente.",
        input_schema: browser::status_schema,
        run: Runner::Text(browser::status),
    },
    Tool {
        name: "browser_open",
        description: "Abre uma nova aba no navegador do projeto no Kikito (abre o painel se \
                      preciso) com uma URL ou termo de busca, e a torna a página atual.",
        input_schema: browser::open_schema,
        run: Runner::Text(browser::open),
    },
    Tool {
        name: "browser_navigate",
        description: "Navega a página atual para uma URL, ou back, forward, reload, e espera \
                      carregar.",
        input_schema: browser::navigate_schema,
        run: Runner::Text(browser::navigate),
    },
    Tool {
        name: "browser_read",
        description: "Lê a página: URL, título, texto visível e os elementos interativos \
                      numerados (ref) para usar em browser_click e browser_type.",
        input_schema: browser::read_schema,
        run: Runner::Text(browser::read),
    },
    Tool {
        name: "browser_click",
        description: "Clica em um elemento (ref de browser_read ou seletor CSS) ou em \
                      coordenadas x/y da viewport, com eventos reais de mouse.",
        input_schema: browser::click_schema,
        run: Runner::Text(browser::click),
    },
    Tool {
        name: "browser_type",
        description: "Digita texto em um campo (ref ou seletor; sem eles, no foco atual). \
                      Opcionalmente limpa antes e pressiona Enter no fim.",
        input_schema: browser::type_schema,
        run: Runner::Text(browser::type_text),
    },
    Tool {
        name: "browser_press",
        description: "Pressiona uma tecla na página (Enter, Tab, Escape, setas…).",
        input_schema: browser::press_schema,
        run: Runner::Text(browser::press),
    },
    Tool {
        name: "browser_eval",
        description: "Executa JavaScript na página e devolve o resultado em JSON.",
        input_schema: browser::eval_schema,
        run: Runner::Text(browser::eval),
    },
    Tool {
        name: "browser_screenshot",
        description: "Captura a tela da página atual (PNG), ou a página inteira com full_page. A aba \
                      precisa estar visível no Kikito.",
        input_schema: browser::screenshot_schema,
        run: Runner::Rich(browser::screenshot),
    },
    Tool {
        name: "browser_console",
        description: "Mensagens do console, exceções JavaScript e avisos do navegador da página, \
                      desde o carregamento.",
        input_schema: browser::console_schema,
        run: Runner::Text(browser::console),
    },
    Tool {
        name: "browser_network",
        description: "Requisições feitas pela página (URL, tipo, status, duração, bytes).",
        input_schema: browser::page_schema,
        run: Runner::Text(browser::network),
    },
    Tool {
        name: "browser_close",
        description: "Fecha a aba atual do navegador do Kikito (ou a de target_id).",
        input_schema: browser::page_schema,
        run: Runner::Text(browser::close),
    },
    Tool {
        name: "browser_wait",
        description: "Espera um texto ou seletor aparecer na página (ou o carregamento \
                      terminar).",
        input_schema: browser::wait_schema,
        run: Runner::Text(browser::wait),
    },
    Tool {
        name: "kikito_update_check",
        description: "Compara a versão instalada do Kikito Terminal com a última release publicada \
                      no GitHub e mostra as notas. Só leitura.",
        input_schema: update::check_schema,
        run: Runner::Text(update::check),
    },
    Tool {
        name: "kikito_update",
        description: "Atualiza o Kikito Terminal: baixa a última release (ou usa o instalador \
                      local em installer), confere o SHA-256 e roda o instalador, que fecha o \
                      Kikito, instala e o reabre. Fecha todos os terminais e agentes abertos no \
                      Kikito, inclusive este servidor; peça confirmação ao usuário antes e passe \
                      confirm: true.",
        input_schema: update::update_schema,
        run: Runner::Text(update::update),
    },
    Tool {
        name: "api_list",
        description: "Lista as coleções, pastas, requisições e variáveis de API salvas pelo \
                      Kikito em <projeto>/.kikito/api.",
        input_schema: api::project_schema,
        run: Runner::Text(api::list),
    },
    Tool {
        name: "api_read",
        description: "Lê um arquivo da pasta .kikito/api do projeto (requisição, coleção ou \
                      conjunto de variáveis), pelo caminho relativo devolvido por api_list.",
        input_schema: api::read_schema,
        run: Runner::Text(api::read),
    },
    Tool {
        name: "http_request",
        description: "Envia uma requisição HTTP e devolve status, cabeçalhos e corpo. Útil para \
                      executar as requisições das coleções do Kikito depois de resolver as \
                      variáveis.",
        input_schema: api::request_schema,
        run: Runner::Text(api::request),
    },
    Tool {
        name: "designs_list",
        description: "Artefatos e design systems do Claude vinculados ao projeto, com o design \
                      system principal, e sugestões da conta com nome parecido.",
        input_schema: designs::list_schema,
        run: Runner::Text(designs::list),
    },
    Tool {
        name: "designs_sync",
        description: "Entrega ao Kikito a lista de artefatos da conta do usuário no claude.ai, \
                      obtida com a sua ferramenta de artefatos. Alimenta o painel Designs; não \
                      vincula nada sozinha.",
        input_schema: designs::sync_schema,
        run: Runner::Text(designs::sync),
    },
    Tool {
        name: "designs_link",
        description: "Vincula artefatos ao projeto (salvo em .kikito/designs.json) e, com main, \
                      define o design system principal.",
        input_schema: designs::link_schema,
        run: Runner::Text(designs::link),
    },
    Tool {
        name: "designs_unlink",
        description: "Tira artefatos do projeto. O artefato continua na conta do usuário.",
        input_schema: designs::unlink_schema,
        run: Runner::Text(designs::unlink),
    },
    Tool {
        name: "ambientes_list",
        description: "Ambientes de desenvolvimento salvos no projeto (.kikito/ambientes.yaml): \
                      serviços, ordem, portas, instruções e se o usuário já confiou nos comandos.",
        input_schema: environments::project_schema,
        run: Runner::Text(environments::list),
    },
    Tool {
        name: "ambientes_detect",
        description: "Procura no projeto o que dá para iniciar (Docker Compose, scripts de \
                      package.json e outros), com portas e dependências sugeridas. Não salva nada.",
        input_schema: environments::project_schema,
        run: Runner::Text(environments::find),
    },
    Tool {
        name: "ambientes_save",
        description: "Salva um ambiente no projeto. Não inicia nada: na primeira vez, o usuário \
                      confere os comandos no Kikito.",
        input_schema: environments::save_schema,
        run: Runner::Text(environments::save),
    },
    Tool {
        name: "ambientes_status",
        description: "Estado atual dos ambientes no Kikito aberto: cada serviço, porta, endereço \
                      e erro.",
        input_schema: environments::status_schema,
        run: Runner::Text(environments::status),
    },
    Tool {
        name: "ambientes_start",
        description: "Inicia um ambiente no Kikito, cada serviço em uma aba e na ordem certa. \
                      Volta logo; acompanhe com ambientes_status. Se o usuário ainda não confiou \
                      nos comandos, abre o painel para ele conferir.",
        input_schema: environments::run_schema,
        run: Runner::Text(environments::start),
    },
    Tool {
        name: "ambientes_stop",
        description: "Para um ambiente iniciado no Kikito. O que outro ambiente ainda usa \
                      continua rodando.",
        input_schema: environments::run_schema,
        run: Runner::Text(environments::stop),
    },
    Tool {
        name: "docker_ps",
        description: "Lista containers Docker (nome, imagem, estado, portas).",
        input_schema: docker::ps_schema,
        run: Runner::Text(docker::ps),
    },
    Tool {
        name: "docker_logs",
        description: "Mostra os logs recentes de um container.",
        input_schema: docker::logs_schema,
        run: Runner::Text(docker::logs),
    },
    Tool {
        name: "docker_control",
        description: "Inicia, para, reinicia, pausa ou retoma um container.",
        input_schema: docker::control_schema,
        run: Runner::Text(docker::control),
    },
    Tool {
        name: "docker_inspect",
        description: "Devolve o docker inspect de um container, imagem, volume ou rede.",
        input_schema: docker::container_schema,
        run: Runner::Text(docker::inspect),
    },
    Tool {
        name: "docker_stats",
        description: "Uso atual de CPU, memória, rede e disco dos containers em execução.",
        input_schema: no_arguments,
        run: Runner::Text(docker::stats),
    },
    Tool {
        name: "docker_exec",
        description: "Executa um comando dentro de um container em execução (sem TTY) e devolve \
                      a saída.",
        input_schema: docker::exec_schema,
        run: Runner::Text(docker::exec),
    },
    Tool {
        name: "docker_images",
        description: "Lista as imagens Docker locais.",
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
                "inputSchema": (tool.input_schema)(),
            })
        })
        .collect()
}

/// Runs `name`, or returns `None` when no tool has that name.
pub fn call(name: &str, arguments: &Value) -> Option<RichResult> {
    TOOLS
        .iter()
        .find(|tool| tool.name == name)
        .map(|tool| match tool.run {
            Runner::Text(run) => run(arguments).map(|text| vec![Content::Text(text)]),
            Runner::Rich(run) => run(arguments),
        })
}

fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {} })
}

fn instance_only() -> Value {
    json!({
        "type": "object",
        "properties": { "instance_id": kikito::instance_property() },
    })
}

pub(crate) fn string_arg<'a>(arguments: &'a Value, name: &str) -> Option<&'a str> {
    arguments
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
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
