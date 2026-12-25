//! Input schemas of the browser tools.

use serde_json::{Map, Value, json};

fn object(properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

/// `properties` plus the ones that say which page to use.
fn on_page(properties: Value, required: &[&str]) -> Value {
    let mut all = match properties {
        Value::Object(properties) => properties,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    };
    all.insert(
        "target_id".to_owned(),
        json!({
            "type": "string",
            "description": "Página alvo (id de browser_status). Padrão: a sua página atual.",
        }),
    );
    all.insert("endpoint".to_owned(), endpoint_property());
    object(Value::Object(all), required)
}

fn on_element(properties: Value, required: &[&str]) -> Value {
    let mut all = properties;
    all["ref"] = json!({ "type": "integer", "description": "Número do elemento em browser_read ou em changed. Vale enquanto a página for a mesma." });
    all["label"] = json!({
        "type": "string",
        "description": "Nome visível do elemento (Salvar, E-mail), no lugar de ref.",
    });
    all["selector"] = json!({ "type": "string", "description": "Seletor CSS, no lugar de ref." });
    on_page(all, required)
}

fn endpoint_property() -> Value {
    json!({
        "type": "string",
        "description": "Outro Chromium, pelo endereço DevTools (ex.: http://127.0.0.1:9222). \
                        Padrão: o navegador do Kikito.",
    })
}

fn accept_dialogs_property() -> Value {
    json!({
        "type": "boolean",
        "description": "Aceita os confirm e prompt que a ação abrir, em vez de recusar. Padrão: \
                        false. Os diálogos voltam na resposta.",
    })
}

pub(crate) fn status_schema() -> Value {
    object(json!({ "endpoint": endpoint_property() }), &[])
}

pub(crate) fn page_schema() -> Value {
    on_page(json!({}), &[])
}

pub(crate) fn open_schema() -> Value {
    object(
        json!({
            "url": {
                "type": "string",
                "description": "Endereço (localhost:3000, https://…) ou termo de busca. Arquivos \
                                locais não abrem: sirva a pasta por HTTP.",
            },
            "show": {
                "type": "boolean",
                "description": "Mostra a aba ao usuário, tirando-o de onde está. Só se ele pediu. \
                                Padrão: false, a aba fica em segundo plano.",
            },
            "test": {
                "type": "boolean",
                "description": "Abre no navegador de testes: sem janela, mais rápido e sem os \
                                logins do usuário. Padrão: false.",
            },
            "context": {
                "type": "string",
                "description": "Nome de um contexto do navegador de testes, com cookies próprios, \
                                para testar dois usuários ao mesmo tempo. Exemplo: ana. Já implica \
                                test.",
            },
            "instance_id": crate::kikito::instance_property(),
        }),
        &["url"],
    )
}

pub(crate) fn close_schema() -> Value {
    on_page(
        json!({
            "all": {
                "type": "boolean",
                "description": "Fecha todas as abas que você abriu, e só elas. Padrão: false.",
            },
        }),
        &[],
    )
}

pub(crate) fn resize_schema() -> Value {
    on_page(
        json!({
            "device": {
                "type": "string",
                "enum": super::screen::device_names(),
                "description": "Tamanho pronto: celular 390 x 844, tablet 820 x 1180, notebook \
                                1366 x 768, desktop 1920 x 1080.",
            },
            "width": {
                "type": "integer",
                "minimum": 200,
                "maximum": 4000,
                "description": "Largura em pixels CSS.",
            },
            "height": {
                "type": "integer",
                "minimum": 200,
                "maximum": 4000,
                "description": "Altura em pixels CSS.",
            },
            "scale": {
                "type": "number",
                "description": "Pixels físicos por pixel CSS, de 0.5 a 4 (2 ou 3 em celular).",
            },
            "mobile": {
                "type": "boolean",
                "description": "Tela de toque, com o comportamento de celular.",
            },
            "theme": {
                "type": "string",
                "enum": ["light", "dark"],
                "description": "Tema que a página vê em prefers-color-scheme.",
            },
            "user_agent": {
                "type": "string",
                "description": "User agent, para sites que decidem o layout por ele.",
            },
            "reset": {
                "type": "boolean",
                "description": "Volta ao tamanho e ao tema da aba. Padrão: false.",
            },
        }),
        &[],
    )
}

pub(crate) fn cdp_schema() -> Value {
    on_page(
        json!({
            "method": {
                "type": "string",
                "description": "Comando do Chrome DevTools Protocol (ex.: \
                                Network.emulateNetworkConditions).",
            },
            "params": {
                "type": "object",
                "description": "Parâmetros do comando, como na documentação. Padrão: {}.",
            },
        }),
        &["method"],
    )
}

pub(crate) fn navigate_schema() -> Value {
    on_page(
        json!({
            "url": {
                "type": "string",
                "description": "Endereço de destino, ou back, forward, reload.",
            },
        }),
        &["url"],
    )
}

pub(crate) fn read_schema() -> Value {
    on_page(
        json!({
            "selector": { "type": "string", "description": "Lê só o que está dentro deste elemento." },
            "query": {
                "type": "string",
                "description": "Devolve só os elementos com este texto no nome, tipo ou link. Não \
                                diferencia maiúsculas nem acentos.",
            },
            "offset": {
                "type": "integer",
                "minimum": 0,
                "description": "Continua o texto a partir deste caractere (next_offset da leitura \
                                anterior). Padrão: 0.",
            },
        }),
        &[],
    )
}

pub(crate) fn click_schema() -> Value {
    on_element(
        json!({
            "action": {
                "type": "string",
                "enum": ["click", "double", "right", "hover"],
                "description": "click clica, double dá dois cliques, right usa o botão direito e \
                                hover só passa o mouse. Padrão: click.",
            },
            "x": {
                "type": "number",
                "description": "Posição horizontal na área visível, em pixels CSS. Use com y, sem \
                                ref nem selector.",
            },
            "y": { "type": "number", "description": "Posição vertical na área visível. Use com x." },
            "accept_dialogs": accept_dialogs_property(),
        }),
        &[],
    )
}

pub(crate) fn type_schema() -> Value {
    on_element(
        json!({
            "text": {
                "type": "string",
                "description": "Texto, data (2026-12-24), hora (14:30), cor (#3b82f6) ou o nome da \
                                opção da lista. Vazio apaga o campo.",
            },
            "clear": {
                "type": "boolean",
                "description": "Troca o valor atual. Com false, escreve no fim dele. Padrão: true.",
            },
            "submit": {
                "type": "boolean",
                "description": "Aperta Enter no fim, para enviar o formulário. Padrão: false.",
            },
            "x": {
                "type": "number",
                "description": "Posição horizontal do campo na área visível, em pixels CSS. Use com \
                                y, sem ref nem selector.",
            },
            "y": { "type": "number", "description": "Posição vertical do campo. Use com x." },
            "accept_dialogs": accept_dialogs_property(),
        }),
        &["text"],
    )
}

pub(crate) fn upload_schema() -> Value {
    on_element(
        json!({
            "files": {
                "type": "array",
                "items": { "type": "string", "description": "Caminho completo de um arquivo." },
                "description": "Arquivos desta máquina, com o caminho completo.",
            },
            "accept_dialogs": accept_dialogs_property(),
        }),
        &["files"],
    )
}

pub(crate) fn press_schema() -> Value {
    on_element(
        json!({
            "key": {
                "type": "string",
                "description": "Enter, Tab, Escape, Space, Backspace, Delete, ArrowUp, ArrowDown, \
                                ArrowLeft, ArrowRight, Home, End, PageUp, PageDown, F1 a F12 ou um \
                                caractere, com Control+, Shift+, Alt+ ou Meta+ antes se preciso. \
                                Para recarregar ou voltar, prefira browser_navigate.",
            },
            "accept_dialogs": accept_dialogs_property(),
        }),
        &["key"],
    )
}

pub(crate) fn eval_schema() -> Value {
    on_page(
        json!({
            "expression": {
                "type": "string",
                "description": "Expressão JavaScript. Promessas são aguardadas. Para várias linhas, \
                                use (() => { …; return valor })().",
            },
            "accept_dialogs": accept_dialogs_property(),
        }),
        &["expression"],
    )
}

pub(crate) fn screenshot_schema() -> Value {
    on_element(
        json!({
            "widths": {
                "type": "array",
                "items": { "type": "integer", "description": "Largura em pixels CSS." },
                "description": "Uma imagem por largura, para comparar breakpoints (ex.: [390, 768, \
                                1280]). Até 6. Abaixo de 640, simula celular.",
            },
            "full_page": {
                "type": "boolean",
                "description": "Captura a página inteira, não só a parte visível. Padrão: false.",
            },
            "width": {
                "type": "integer",
                "minimum": 200,
                "maximum": 4000,
                "description": "Largura de tela a simular, em pixels CSS. Padrão: a da aba.",
            },
            "height": {
                "type": "integer",
                "minimum": 200,
                "maximum": 4000,
                "description": "Altura de tela a simular. Padrão: a da aba.",
            },
            "mobile": {
                "type": "boolean",
                "description": "Simula um celular (390 x 844 sem width e height). Padrão: false.",
            },
        }),
        &[],
    )
}

pub(crate) fn console_schema() -> Value {
    on_page(
        json!({
            "only_errors": {
                "type": "boolean",
                "description": "Só erros e exceções. Padrão: false.",
            },
            "clear": {
                "type": "boolean",
                "description": "Limpa o registro depois de ler, para ver só o que vier depois. \
                                Padrão: false.",
            },
        }),
        &[],
    )
}

pub(crate) fn network_schema() -> Value {
    on_page(
        json!({
            "filter": {
                "type": "string",
                "description": "Só requisições com este texto na URL, no método ou no tipo.",
            },
            "only_failed": {
                "type": "boolean",
                "description": "Só as que falharam ou responderam 400 ou mais. Padrão: false.",
            },
            "id": {
                "type": "string",
                "description": "Mostra cabeçalhos, corpo enviado e resposta da requisição com este \
                                id da lista.",
            },
        }),
        &[],
    )
}

pub(crate) fn wait_schema() -> Value {
    on_page(
        json!({
            "text": { "type": "string", "description": "Espera este texto na página." },
            "selector": { "type": "string", "description": "Espera um elemento com este seletor CSS." },
            "url": { "type": "string", "description": "Espera o endereço conter este trecho." },
            "gone": {
                "type": "boolean",
                "description": "Espera sumir em vez de aparecer. Padrão: false.",
            },
            "timeout_secs": {
                "type": "integer",
                "minimum": 1,
                "maximum": 600,
                "description": "Tempo máximo em segundos. Padrão: 15.",
            },
        }),
        &[],
    )
}
