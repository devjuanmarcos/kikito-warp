use super::*;
use crate::model::{HistorySource, HttpMethod};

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

fn manual(name: &str, value: &str) -> Variable {
    Variable {
        name: name.to_owned(),
        value: value.to_owned(),
        ..Default::default()
    }
}

#[test]
fn a_request_changed_by_someone_else_is_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let info = info(&default_collection("fixture"));
    let reference = RequestRef::new("", "login");
    let opened = ApiRequest::new("Login");
    let mut theirs = opened.clone();
    theirs.url = "http://deles/".to_owned();
    let mut mine = opened.clone();
    mine.url = "http://meu/".to_owned();
    save_request(dir.path(), &info, &reference, &theirs).unwrap();
    let update = |known: &ApiRequest| {
        update_request(dir.path(), &info, &reference, Some(known), &mine).unwrap()
    };
    assert_eq!(update(&opened), Some(theirs.clone()));
    assert_eq!(update(&theirs), None);
    let saved = load_collection(dir.path(), "fixture").unwrap();
    assert_eq!(saved.request(&reference).unwrap().request, mine);
}

#[test]
fn variables_changed_by_someone_else_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let info = info(&default_collection("fixture"));
    let mut known = Environment::new("local", "Local");
    known.variables = vec![manual("a", "1"), manual("b", "1"), manual("c", "1")];
    let mut theirs = known.clone();
    theirs.name = "Deles".to_owned();
    theirs.variables[0].value = "2".to_owned();
    theirs.variables.push(manual("nova", "x"));
    save_environment(dir.path(), &info, &theirs).unwrap();
    let mut mine = known.clone();
    mine.variables[1].value = "3".to_owned();
    mine.variables.remove(2);
    let merged = update_environment(dir.path(), &info, Some(&known), &mine).unwrap();
    assert_eq!(merged.name, "Deles");
    assert_eq!(
        merged.variables,
        [manual("a", "2"), manual("b", "3"), manual("nova", "x")]
    );
    let saved = load_collection(dir.path(), "fixture").unwrap();
    assert_eq!(saved.environment("local"), Some(&merged));
}

#[test]
fn additions_leave_existing_files_alone() {
    let dir = tempfile::tempdir().unwrap();
    let known = default_collection("fixture");
    let info = info(&known);
    ensure_collection(dir.path(), &info).unwrap();
    let broken = request_path(dir.path(), &info.slug, &RequestRef::new("", "login"));
    std::fs::write(&broken, "name: [").unwrap();
    let mut merged = known.clone();
    merged.folders[0].requests.push(StoredRequest {
        reference: RequestRef::new("", "login"),
        request: ApiRequest::new("Login"),
    });
    save_additions(dir.path(), &known, &merged).unwrap();
    assert_eq!(std::fs::read_to_string(&broken).unwrap(), "name: [");
    let saved = load_collection(dir.path(), "fixture").unwrap();
    assert!(saved.request(&RequestRef::new("", "login-2")).is_some());
    assert!(saved.environment("local").is_some());
}

fn entry(index: usize) -> HistoryEntry {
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
    }
}

#[test]
fn an_unreadable_history_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    append_history(dir.path(), entry(1)).unwrap();
    let local = api_root(dir.path()).join(LOCAL_DIR);
    std::fs::write(local.join(HISTORY_FILE), "[{").unwrap();
    assert_eq!(append_history(dir.path(), entry(2)).unwrap().len(), 1);
    let kept = std::fs::read_to_string(local.join("history-ilegivel.json")).unwrap();
    assert_eq!(kept, "[{");
    let leftovers = std::fs::read_dir(&local)
        .unwrap()
        .filter(|file| {
            let path = file.as_ref().unwrap().path();
            path.extension().is_some_and(|extension| extension == "tmp")
        })
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn history_keeps_newest_entries_first() {
    let dir = tempfile::tempdir().unwrap();
    for index in 0..(HISTORY_LIMIT + 5) {
        append_history(dir.path(), entry(index)).unwrap();
    }
    let history = load_history(dir.path());
    assert_eq!(history.len(), HISTORY_LIMIT);
    assert_eq!(history[0].url, format!("/{}", HISTORY_LIMIT + 4));
}

#[test]
fn chained_values_persist_locally() {
    let dir = tempfile::tempdir().unwrap();
    let pair = |value: &str| vec![("token".to_owned(), value.to_owned())];
    save_captured(dir.path(), "local", pair("abc")).unwrap();
    let values = save_captured(dir.path(), "staging", pair("def")).unwrap();
    assert_eq!(load_chained_values(dir.path()), values);
    assert_eq!(values.get("local", "token").unwrap(), "abc");
    assert_eq!(values.get("staging", "token").unwrap(), "def");
}

#[test]
fn the_fingerprint_follows_what_the_tab_shows() {
    let dir = tempfile::tempdir().unwrap();
    let empty = fingerprint(dir.path());
    let info = info(&default_collection("x"));
    let reference = RequestRef::new("", "a");
    save_request(dir.path(), &info, &reference, &ApiRequest::new("A")).unwrap();
    let saved = fingerprint(dir.path());
    assert_ne!(empty, saved);
    drop(updating(dir.path()));
    assert_eq!(fingerprint(dir.path()), saved);
    save_request(dir.path(), &info, &reference, &ApiRequest::new("AB")).unwrap();
    assert_ne!(fingerprint(dir.path()), saved);
}

#[test]
fn unreadable_files_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let info = info(&default_collection("x"));
    save_request(
        dir.path(),
        &info,
        &RequestRef::new("p", "a"),
        &ApiRequest::new("A"),
    )
    .unwrap();
    let broken = api_root(dir.path())
        .join(&info.slug)
        .join("p")
        .join("b.yaml");
    fs::write(broken, "method: [").unwrap();
    let problems = unreadable_files(dir.path(), &info.slug);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].0, "p/b.yaml");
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
