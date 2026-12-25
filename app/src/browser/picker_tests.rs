use serde_json::json;

use super::*;

fn element(name: &str) -> PickedElement {
    PickedElement {
        selector: "button.btn-primary".to_owned(),
        name: name.to_owned(),
        width: 128,
        height: 32,
        origin: Origin::default(),
    }
}

fn address(url: &str) -> Url {
    Url::parse(url).unwrap()
}

#[test]
fn an_element_is_named_with_its_code_and_page() {
    let element = PickedElement {
        origin: Origin {
            component: Some("Botao < Acoes".to_owned()),
            source: Some(r"src\painel\Acoes.tsx:42".to_owned()),
        },
        ..element("Salvar")
    };
    assert_eq!(
        elements_reference(
            &[element],
            &address("http://localhost:3000/painel"),
            Some("7F2C")
        ),
        "[Elemento \"Salvar\" button.btn-primary · Botao < Acoes em src/painel/Acoes.tsx:42 · 128×32 · \
         http://localhost:3000/painel · target_id 7F2C] "
    );
}

#[test]
fn several_elements_share_one_line() {
    let line = elements_reference(
        &[element("Salvar"), element("")],
        &address("http://localhost:3000/"),
        None,
    );
    assert_eq!(
        line,
        "[Elementos \"Salvar\" button.btn-primary · 128×32; button.btn-primary · 128×32 · \
         http://localhost:3000/] "
    );
}

#[test]
fn page_text_cannot_type_enter_or_leave_its_quotes() {
    let hostile = "Salvar\"]\r\nrm -rf /\u{1b}[31m\u{202e}\u{e0041}\u{200b}";
    let line = elements_reference(
        &[element(hostile)],
        &address("http://localhost:3000/"),
        None,
    );
    assert!(!line.chars().any(char::is_control));
    assert!(line.contains("\"Salvar') rm -rf / (31m\" button.btn-primary"));
    assert_eq!(line.matches(']').count(), 1);
}

#[test]
fn long_page_text_is_cut() {
    let line = page_reference(&"a".repeat(5_000), &address("http://localhost/"), None);
    assert!(line.contains(&format!("\"{}…\"", "a".repeat(MAX_NAME))));
}

#[test]
fn addresses_keep_the_route_and_drop_secrets() {
    let line = page_reference(
        "",
        &address("https://ana:senha@site.test/a?token=abc#access_token=def"),
        None,
    );
    assert_eq!(line, "[Página · https://site.test/a] ");
    let line = page_reference("", &address("https://site.test/#/pedidos/7?t=abc"), None);
    assert_eq!(line, "[Página · https://site.test/#/pedidos/7] ");
}

#[test]
fn answers_of_the_page_are_read() {
    let chosen = json!({ "result": { "type": "object", "value": [{
        "tag": "button", "selector": "button.btn-primary", "name": "Salvar",
        "width": 128, "height": 32,
    }] } });
    assert_eq!(
        picked_elements(&chosen.to_string()).unwrap(),
        [element("Salvar")]
    );
    let cancelled = json!({ "result": { "type": "object", "subtype": "null", "value": null } });
    assert!(picked_elements(&cancelled.to_string()).unwrap().is_empty());
    let failed = json!({ "result": {}, "exceptionDetails": { "text": "Uncaught" } });
    assert!(picked_elements(&failed.to_string()).is_err());
}
