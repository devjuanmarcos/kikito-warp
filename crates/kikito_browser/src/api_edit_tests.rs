use std::path::PathBuf;

use kikito_api::assertions::syntax_errors;
use kikito_api::storage::load_collection;

use super::*;

const GUIDE: &str = include_str!("guides/api.md");

fn project() -> (tempfile::TempDir, Value) {
    let project = tempfile::tempdir().unwrap();
    let folder = json!(project.path());
    (project, folder)
}

fn report(result: ToolResult) -> Value {
    serde_json::from_str(&result.unwrap()).unwrap()
}

#[test]
fn what_is_saved_is_what_the_tab_reads() {
    let (project, folder) = project();
    let arguments = json!({
        "project": folder,
        "requests": [{
            "folder": "Clientes",
            "name": "Criar cliente",
            "method": "post",
            "url": "/clientes",
            "params": { "avisar": true },
            "headers": [{ "name": "X-Tenant", "value": "1", "enabled": false }],
            "auth": { "type": "bearer" },
            "body": { "nome": "Ana" },
            "tests": ["status == 201", "json $.id exists"],
        }],
    });
    let saved = report(save(&arguments));
    assert_eq!(saved["created"], 1);
    assert_eq!(
        saved["secrets_without_local_value"],
        json!(["token (Base)"])
    );
    let collection = load_collection(project.path(), "x").unwrap();
    let request = &collection.requests().next().unwrap().request;
    assert_eq!(request.method, HttpMethod::Post);
    assert_eq!(request.params[0].value, "true");
    assert!(!request.headers[0].enabled);
    assert_eq!(
        request.auth,
        RequestAuth::Bearer {
            token: "{{token}}".into()
        }
    );
    assert_eq!(request.body.kind, BodyKind::Json);
    assert_eq!(request.body.content, "{\n  \"nome\": \"Ana\"\n}");
    assert_eq!(request.tests, "status == 201\njson $.id exists");
    assert_eq!(report(save(&arguments))["unchanged"], 1);
}

#[test]
fn bodies_of_every_kind() {
    let kind = |value: Value| {
        let body = body(Some(&value)).unwrap().unwrap();
        (body.kind, body.content)
    };
    assert_eq!(kind(json!(null)), (BodyKind::None, String::new()));
    assert_eq!(kind(json!("olá")), (BodyKind::Text, "olá".to_owned()));
    assert_eq!(
        kind(json!("{\"b\":1,\"a\":2}")),
        (BodyKind::Json, "{\"b\":1,\"a\":2}".to_owned())
    );
    assert_eq!(kind(json!([1])).0, BodyKind::Json);
    assert_eq!(
        kind(json!({ "type": "form", "content": { "a": 1 } })),
        (BodyKind::Form, "a=1".to_owned())
    );
    let graphql = json!({ "type": "graphql", "content": "{ a }", "variables": { "id": 1 } });
    let graphql =
        parse_request(&json!({ "name": "A", "url": "/graphql", "body": graphql })).unwrap();
    assert_eq!(graphql.method, Some(HttpMethod::Post));
    let graphql = graphql.body.unwrap();
    assert_eq!(
        (
            graphql.kind,
            graphql.content.as_str(),
            graphql.variables.as_str()
        ),
        (BodyKind::Graphql, "{ a }", "{\n  \"id\": 1\n}")
    );
    let refused = json!({ "type": "graphql", "content": { "query": "{ a }" } });
    assert!(body(Some(&refused)).is_err());
    // A body that happens to have a field called type is still a body.
    let own = kind(json!({ "type": "urgente", "content": "x" }));
    assert!(own.1.contains("urgente"));
}

#[test]
fn mistakes_say_where_they_are_and_how_to_fix_them() {
    let (project, folder) = project();
    let error = |request: Value| {
        save(&json!({ "project": folder, "requests": [{ "url": "/ok" }, request] })).unwrap_err()
    };
    for (request, expected) in [
        (
            json!({ "path": "/a" }),
            "requests[1]: campo desconhecido «path» (use url)",
        ),
        (
            json!({ "url": "/a", "method": "FOO" }),
            "requests[1]: método «FOO»",
        ),
        (
            json!({ "url": "/a", "tests": "deu certo" }),
            "requests[1]: asserção inválida",
        ),
        (
            json!({ "url": "/a", "auth": { "type": "apikey" } }),
            "use headers ou params",
        ),
        (
            json!({ "url": "/a", "auth": { "type": "oauth2", "client_id": "app" } }),
            "precisa de token_url e client_id",
        ),
        (
            json!({ "url": "/a", "auth": { "type": "oauth2", "grant": "password" } }),
            "auth.grant «password» não existe",
        ),
        (
            json!({ "url": "/a", "auth": { "type": "bearer", "scope": "x" } }),
            "campo desconhecido «scope»",
        ),
        (json!({ "name": "Sem url" }), "informe url"),
        (
            json!({ "url": "/a", "key": "nada/disso" }),
            "não existe a requisição",
        ),
        (
            json!({ "url": "/a", "params": { "x": [1] } }),
            "params.x precisa ser texto",
        ),
        (
            json!({ "url": "/a", "headers": { "X Y": "1" } }),
            "cabeçalho com nome inválido",
        ),
    ] {
        let error = error(request);
        assert!(error.contains(expected), "{error}");
    }
    assert!(
        save(&json!({ "project": folder }))
            .unwrap_err()
            .contains("Exemplo")
    );
    assert!(!project.path().join(".kikito").exists());
}

#[test]
fn an_oauth2_login_is_saved_without_its_secret() {
    let (project, folder) = project();
    save(&json!({
        "project": folder,
        "collection": "Loja",
        "requests": [{ "name": "Perfil", "url": "/perfil", "auth": {
            "type": "oauth2",
            "grant": "client_credentials",
            "token_url": "https://login.exemplo.com/token",
            "client_id": "kikito",
            "client_secret": "segredo-do-cliente",
            "client_auth": "body",
        } }],
    }))
    .unwrap();
    let file = project.path().join(".kikito/api/loja/perfil.yaml");
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains("grant: client_credentials"), "{text}");
    assert!(text.contains("client_auth: body"), "{text}");
    assert!(!text.contains("segredo-do-cliente"), "{text}");
}

#[test]
fn imports_openapi_and_postman_without_duplicating() {
    let (project, folder) = project();
    let openapi = "openapi: 3.0.0\ninfo: { title: Loja }\nservers: [{ url: /v1 }]\npaths:\n  \
                   /pedidos/{id}:\n    get: { tags: [Pedidos], summary: Buscar }\n";
    std::fs::write(project.path().join("api.yaml"), openapi).unwrap();
    let postman = json!({
        "info": { "name": "Antiga" },
        "variable": [{ "key": "chave", "value": "valor-secreto", "type": "secret" }],
        "item": [
            { "name": "Pedido", "request": { "method": "GET", "url": "{{baseUrl}}/pedidos/{{pedido}}" } },
            { "name": "Novo", "request": { "method": "POST", "url": "{{baseUrl}}/pedidos" } },
        ],
    });
    let file: PathBuf = project.path().join("antiga.json");
    std::fs::write(&file, postman.to_string()).unwrap();

    let arguments =
        json!({ "project": folder, "path": "api.yaml", "base_url": "http://localhost:1/v1/" });
    let first = report(import(&arguments));
    assert_eq!(first["collection"]["name"], "Loja");
    assert_eq!(first["created"], 1);
    assert_eq!(report(import(&arguments))["unchanged"], 1);
    let second = report(import(&json!({ "project": folder, "path": file })));
    assert_eq!(
        (&second["created"], &second["unchanged"]),
        (&json!(1), &json!(1))
    );
    let collection = load_collection(project.path(), "x").unwrap();
    assert_eq!(collection.requests().count(), 2);
    let base = collection.base_environment().unwrap();
    assert_eq!(
        base.variable("baseUrl").unwrap().value,
        "http://localhost:1/v1"
    );
    assert!(base.variable("chave").unwrap().secret);
    assert!(import(&json!({ "project": folder, "path": "nada.json" })).is_err());
}

#[test]
fn every_server_becomes_an_environment() {
    let servers = [
        ("Produção".to_owned(), "https://api.x.com".to_owned()),
        (String::new(), "/v2".to_owned()),
    ];
    let mut notes = Vec::new();
    let environments = import_environments(
        &Imported::default(),
        &servers,
        Some("http://localhost:5000/swagger.json"),
        None,
        |_, _| false,
        &mut notes,
    );
    let described: Vec<_> = environments
        .iter()
        .map(|e| (e.name.as_str(), e.variables[0].value.as_deref().unwrap()))
        .collect();
    assert_eq!(
        described,
        [
            ("Base", "https://api.x.com"),
            ("Produção", "https://api.x.com"),
            ("localhost", "http://localhost:5000/v2"),
        ]
    );
}

#[test]
fn deleting_asks_first() {
    let (project, folder) = project();
    save(&json!({ "project": folder, "requests": [{ "name": "A", "url": "/a" }] })).unwrap();
    let mut arguments = json!({ "project": folder, "requests": ["GET /a"] });
    let error = delete(&arguments).unwrap_err();
    assert!(
        error.contains("confirm: true") && error.contains("requisição «a»"),
        "{error}"
    );
    arguments["confirm"] = json!("true");
    assert!(delete(&arguments).is_err());
    arguments["confirm"] = json!(true);
    assert!(delete(&arguments).unwrap().contains("lixeira"));
    assert_eq!(
        load_collection(project.path(), "x")
            .unwrap()
            .requests()
            .count(),
        0
    );
}

#[test]
fn the_example_of_the_guide_works() {
    let start = GUIDE.find("\n{\n").unwrap();
    let end = GUIDE.find("\n}\n").unwrap() + 2;
    let mut example: Value = serde_json::from_str(&GUIDE[start..end]).unwrap();
    let project = tempfile::tempdir().unwrap();
    example["project"] = json!(project.path());
    let report: Value = serde_json::from_str(&save(&example).unwrap()).unwrap();
    assert_eq!(report["created"], 3);
    assert_eq!(report["undefined_variables"], json!(["id"]));
    assert_eq!(
        report["secrets_without_local_value"],
        json!(["senhaAdmin (Base)"])
    );
}

#[test]
fn the_assertions_of_the_guide_are_valid() {
    let section = GUIDE.split("## Asserções").nth(1).unwrap();
    let section = section.split("\n## ").next().unwrap();
    let lines: Vec<&str> = section
        .lines()
        .skip(1)
        .filter(|line| *line != "```")
        .flat_map(|line| line.split(" | "))
        .collect();
    assert!(lines.len() > 8);
    assert_eq!(syntax_errors(&lines.join("\n")), []);
}

#[test]
fn an_agent_builds_a_collection_through_the_protocol() {
    let (project, folder) = project();
    let call = |name: &str, mut arguments: Value| {
        arguments["project"] = folder.clone();
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": arguments } })
    };
    // A server of the machine running the test could answer at the default address.
    let unreachable = json!([{ "name": "Base", "variables": [
        { "name": "baseUrl", "value": "" }
    ] }]);
    let messages = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        call(
            "api_save",
            json!({ "requests": [
                { "folder": "Clientes", "name": "Listar", "url": "/clientes" },
                { "folder": "Clientes", "name": "Excluir", "method": "DELETE", "url": "/clientes/{id}" },
            ], "environments": unreachable }),
        ),
        call("api_list", json!({})),
        call("api_run", json!({ "request": "Listar" })),
        call("api_delete", json!({ "whole_collection": true })),
        call("api_save", json!({ "rotas": [] })),
    ];
    let input = messages.map(|message| message.to_string()).join("\n");
    let mut output = Vec::new();
    crate::mcp::serve(input.as_bytes(), &mut output).unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let result = |index: usize| {
        let result = &replies[index]["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (result["isError"] == json!(true), text)
    };
    let names = replies[1]["result"]["tools"].to_string();
    for name in [
        "api_save",
        "api_import",
        "api_move",
        "api_delete",
        "api_run",
    ] {
        assert!(names.contains(&format!("\"name\":\"{name}\"")), "{name}");
    }
    assert!(!result(2).0, "{}", result(2).1);
    assert!(result(3).1.contains("clientes/excluir"));
    let (failed, unset) = result(4);
    assert!(failed && unset.contains("baseUrl"), "{unset}");
    let (failed, preview) = result(5);
    assert!(failed && preview.contains("confirm: true"), "{preview}");
    assert!(result(6).1.contains("parâmetro desconhecido: rotas"));
    assert_eq!(
        load_collection(project.path(), "x")
            .unwrap()
            .requests()
            .count(),
        2
    );
}

#[test]
fn imports_insomnia_with_its_environments() {
    let (project, folder) = project();
    let export = "type: collection.insomnia.rest/5.0\nname: Loja\ncollection:\n  - name: A/B\n    \
                  children:\n      - { name: Listar, method: GET, url: '{{ _.base_url }}/clientes', \
                  authentication: { type: bearer, token: abc-literal } }\nenvironments:\n  name: \
                  Base Environment\n  data: { host: 'http://localhost:1', base_url: '{{ _.host }}/v1' }\n  \
                  subEnvironments:\n    - { name: Produção, data: { host: 'https://api.exemplo.com' } }\n";
    std::fs::write(project.path().join("insomnia.yaml"), export).unwrap();
    let arguments = json!({ "project": folder, "path": "insomnia.yaml" });
    let first = report(import(&arguments));
    assert_eq!(first["created"], 1, "{first}");
    assert_eq!(report(import(&arguments))["unchanged"], 1);

    let collection = load_collection(project.path(), "x").unwrap();
    assert!(collection.folders.iter().any(|folder| folder.path == "a-b"));
    let value = |environment: &str, name: &str| {
        edit::find_environment(&collection, environment)
            .unwrap()
            .variable(name)
            .map(|variable| variable.value.clone())
    };
    assert_eq!(value("Base", "baseUrl"), None);
    assert_eq!(value("Base", "base_url").unwrap(), "http://localhost:1/v1");
    assert_eq!(
        value("Produção", "base_url").unwrap(),
        "https://api.exemplo.com/v1"
    );
    assert!(!format!("{collection:?}").contains("abc-literal"));
}

#[test]
fn an_empty_project_says_how_to_go_on() {
    let (project, folder) = project();
    let empty = report(crate::api::list(&json!({ "project": folder })));
    let next = empty["next_step"].as_str().unwrap();
    for part in [
        "api_save",
        "api_import",
        "kikito_guia({\"topico\":\"api\"})",
    ] {
        assert!(next.contains(part), "{part}");
    }
    assert_eq!(empty["example"]["tool"], "api_save");
    let mut arguments = empty["example"]["arguments"].clone();
    arguments["project"] = folder;
    assert_eq!(report(save(&arguments))["created"], 2);
    assert_eq!(
        load_collection(project.path(), "x")
            .unwrap()
            .requests()
            .count(),
        2
    );
}
