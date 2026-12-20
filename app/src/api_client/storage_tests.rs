use super::*;
use crate::api_client::model::{HistorySource, HttpMethod};

fn info(collection: &Collection) -> CollectionInfo {
    CollectionInfo::from(collection)
}

#[test]
fn slugify_folds_accents_and_separators() {
    assert_eq!(slugify("Usuários"), "usuarios");
    assert_eq!(slugify("Criar pedido"), "criar-pedido");
    assert_eq!(slugify("  Ação / Edição!! "), "acao-edicao");
    assert_eq!(slugify("fixture API"), "fixture-api");
    assert_eq!(slugify("???"), "requisicao");
}

#[test]
fn missing_folder_yields_unsaved_default_collection() {
    let dir = tempfile::tempdir().unwrap();
    let collection = load_collection(dir.path(), "fixture").unwrap();
    assert_eq!(collection.name, "fixture API");
    assert_eq!(collection.slug, "fixture-api");
    assert!(collection.base_environment().is_some());
    assert!(collection.environment("local").is_some());
    assert!(!api_root(dir.path()).exists());
}

#[test]
fn saved_requests_and_environments_load_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut collection = default_collection("fixture");
    let info = info(&collection);
    let folder = create_folder(dir.path(), &info, "", "Pedidos").unwrap();
    assert_eq!(folder, "pedidos");

    let mut login = ApiRequest::new("Login");
    login.method = HttpMethod::Post;
    save_request(dir.path(), &info, &RequestRef::new("", "login"), &login).unwrap();
    let mut second = ApiRequest::new("B listar");
    second.seq = Some(1);
    let first = ApiRequest::new("A criar");
    save_request(
        dir.path(),
        &info,
        &RequestRef::new("pedidos", "listar"),
        &second,
    )
    .unwrap();
    save_request(
        dir.path(),
        &info,
        &RequestRef::new("pedidos", "criar"),
        &first,
    )
    .unwrap();

    collection.environments[1].variables.push(Variable {
        name: "token".to_owned(),
        value: "x".to_owned(),
        ..Default::default()
    });
    for environment in &collection.environments {
        save_environment(dir.path(), &info, environment).unwrap();
    }

    let loaded = load_collection(dir.path(), "ignorado").unwrap();
    assert_eq!(loaded.name, "fixture API");
    assert_eq!(loaded.folders.len(), 2);
    assert_eq!(loaded.folders[0].path, "");
    assert_eq!(loaded.folders[0].requests[0].request.name, "Login");
    assert_eq!(loaded.folders[1].name, "Pedidos");
    let names: Vec<&str> = loaded.folders[1]
        .requests
        .iter()
        .map(|stored| stored.request.name.as_str())
        .collect();
    assert_eq!(names, vec!["B listar", "A criar"]);
    assert_eq!(loaded.environments[0].id, "base");
    assert_eq!(
        loaded
            .environment("local")
            .unwrap()
            .variable("token")
            .unwrap()
            .value,
        "x"
    );
    assert!(
        loaded
            .request(&RequestRef::new("pedidos", "criar"))
            .is_some()
    );

    let gitignore = std::fs::read_to_string(api_root(dir.path()).join(".gitignore")).unwrap();
    assert_eq!(gitignore, ".local/\n");
    let yaml = std::fs::read_to_string(api_root(dir.path()).join("fixture-api").join("login.yaml"))
        .unwrap();
    assert!(!yaml.starts_with("---"));
}

#[test]
fn new_request_files_do_not_collide() {
    let dir = tempfile::tempdir().unwrap();
    let collection = default_collection("fixture");
    let info = info(&collection);
    let file = new_request_file(dir.path(), &info, "", "Nova requisição");
    assert_eq!(file, "nova-requisicao");
    save_request(
        dir.path(),
        &info,
        &RequestRef::new("", &file),
        &ApiRequest::new("Nova requisição"),
    )
    .unwrap();
    assert_eq!(
        new_request_file(dir.path(), &info, "", "Nova requisição"),
        "nova-requisicao-2"
    );
    assert_eq!(
        new_request_file(dir.path(), &info, "", "collection"),
        "collection-2"
    );
}

#[test]
fn deleting_requests_and_environments() {
    let dir = tempfile::tempdir().unwrap();
    let collection = default_collection("fixture");
    let info = info(&collection);
    let reference = RequestRef::new("", "login");
    save_request(dir.path(), &info, &reference, &ApiRequest::new("Login")).unwrap();
    delete_request(dir.path(), &info, &reference).unwrap();
    delete_request(dir.path(), &info, &reference).unwrap();
    assert!(
        load_collection(dir.path(), "fixture")
            .unwrap()
            .request(&reference)
            .is_none()
    );
    assert!(delete_environment(dir.path(), &info, "base").is_err());
    delete_environment(dir.path(), &info, "local").unwrap();
}

#[test]
fn history_keeps_newest_entries_first() {
    let dir = tempfile::tempdir().unwrap();
    for index in 0..(HISTORY_LIMIT + 5) {
        append_history(
            dir.path(),
            HistoryEntry {
                method: HttpMethod::Get,
                url: format!("/{index}"),
                status: Some(200),
                error: None,
                elapsed_ms: 10,
                at: index as i64,
                environment: "Local".to_owned(),
                request: None,
                source: HistorySource::User,
            },
        )
        .unwrap();
    }
    let history = load_history(dir.path());
    assert_eq!(history.len(), HISTORY_LIMIT);
    assert_eq!(history[0].url, format!("/{}", HISTORY_LIMIT + 4));
}

#[test]
fn chained_values_persist_locally() {
    let dir = tempfile::tempdir().unwrap();
    let mut values = ChainedValues::default();
    values.set("local", "token", "abc".to_owned());
    save_chained_values(dir.path(), &values).unwrap();
    assert_eq!(load_chained_values(dir.path()), values);
}

#[test]
fn environments_sort_base_first() {
    let mut environments = vec![
        Environment::new("staging", "Staging"),
        Environment::new("base", "Base"),
        Environment::new("local", "Local"),
    ];
    sort_environments(&mut environments);
    let ids: Vec<&str> = environments.iter().map(|env| env.id.as_str()).collect();
    assert_eq!(ids, vec!["base", "local", "staging"]);
}
