use super::*;
use crate::storage::{api_root, load_collection, load_local_secrets};

fn route(folder: &str, name: &str, method: HttpMethod, url: &str) -> RequestEdit {
    RequestEdit {
        folder: Some(folder.to_owned()),
        name: Some(name.to_owned()),
        method: Some(method),
        url: Some(url.to_owned()),
        ..Default::default()
    }
}

fn batch(requests: Vec<RequestEdit>) -> Batch {
    Batch {
        requests,
        created_by: Some("Claude".to_owned()),
        ..Default::default()
    }
}

fn shop() -> Batch {
    let mut login = route("Autenticação", "Entrar", HttpMethod::Post, "/auth/login");
    login.body = Some(RequestBody {
        kind: BodyKind::Json,
        content: "{\n  \"email\": \"a@b.com\",\n  \"password\": \"senha-secreta\"\n}".to_owned(),
        ..Default::default()
    });
    login.tests = Some("status 2xx\njson $.token exists".to_owned());
    let mut list = route("Clientes", "Listar clientes", HttpMethod::Get, "/clientes");
    list.auth = Some(RequestAuth::Bearer {
        token: "{{token}}".to_owned(),
    });
    let get = route(
        "Clientes",
        "Buscar cliente",
        HttpMethod::Get,
        "/clientes/{id:int}",
    );
    Batch {
        environments: vec![
            EnvironmentEdit {
                name: "Base".to_owned(),
                variables: vec![
                    VariableEdit {
                        name: "baseUrl".to_owned(),
                        value: Some("http://localhost:5000".to_owned()),
                        ..Default::default()
                    },
                    VariableEdit {
                        name: "token".to_owned(),
                        from: Some(ChainedSource {
                            request: "POST /auth/login".to_owned(),
                            path: "$.token".to_owned(),
                        }),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            EnvironmentEdit {
                name: "Produção".to_owned(),
                variables: vec![VariableEdit {
                    name: "baseUrl".to_owned(),
                    value: Some("https://api.loja.com".to_owned()),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..batch(vec![login, list, get])
    }
}

/// Text of every file git would see.
fn versioned(project: &Path) -> String {
    let mut text = String::new();
    let mut pending = vec![api_root(project)];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            if entry.file_name() == ".local" {
                continue;
            }
            if entry.path().is_dir() {
                pending.push(entry.path());
            } else {
                text.push_str(&std::fs::read_to_string(entry.path()).unwrap());
            }
        }
    }
    text
}

fn changes(report: &Report) -> Vec<Change> {
    report.requests.iter().map(|saved| saved.change).collect()
}

#[test]
fn a_whole_collection_is_saved_at_once_and_loads_back() {
    let project = tempfile::tempdir().unwrap();
    let report = save(project.path(), Some("Loja"), &shop(), false).unwrap();
    assert!(report.is_new_collection);
    assert_eq!(changes(&report), [Change::Created; 3]);
    assert_eq!(report.undefined, ["id"]);
    assert_eq!(report.stored_secrets, ["password (Base)"]);

    let loaded = load_collection(project.path(), "x").unwrap();
    assert_eq!(loaded.name, "Loja");
    let folders: Vec<_> = loaded
        .folders
        .iter()
        .map(|f| (f.path.as_str(), f.name.as_str()))
        .collect();
    assert_eq!(
        folders,
        [
            ("", ""),
            ("autenticacao", "Autenticação"),
            ("clientes", "Clientes")
        ]
    );
    let get = &loaded
        .request(&RequestRef::from_key("clientes/buscar-cliente"))
        .unwrap()
        .request;
    assert_eq!(get.url, "{{baseUrl}}/clientes/{{id}}");
    assert_eq!(get.created_by.as_deref(), Some("Claude"));
    let clients: Vec<_> = loaded.folders[2]
        .requests
        .iter()
        .map(|r| r.request.name.as_str())
        .collect();
    assert_eq!(clients, ["Listar clientes", "Buscar cliente"]);
    let token = loaded
        .base_environment()
        .unwrap()
        .variable("token")
        .unwrap();
    assert_eq!(token.from.as_ref().unwrap().request, "autenticacao/entrar");
    assert_eq!(loaded.default_environment().unwrap().name, "Base");

    assert!(!versioned(project.path()).contains("senha-secreta"));
    let secrets = load_local_secrets(project.path());
    assert_eq!(secrets.get("base", "password").unwrap(), "senha-secreta");
}

#[test]
fn saving_again_changes_nothing() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), Some("Loja"), &shop(), false).unwrap();
    let before = storage::fingerprint(project.path());
    let report = save(project.path(), None, &shop(), false).unwrap();
    assert!(!report.is_new_collection);
    assert_eq!(changes(&report), [Change::Unchanged; 3]);
    assert!(
        report
            .environments
            .iter()
            .all(|(_, change)| *change == Change::Unchanged)
    );
    assert_eq!(storage::fingerprint(project.path()), before);
}

#[test]
fn the_route_finds_a_renamed_request_and_keeps_what_was_not_sent() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), None, &shop(), false).unwrap();
    let edit = route(
        "Outra",
        "Achar cliente",
        HttpMethod::Get,
        "{{baseUrl}}/clientes/:clienteId",
    );
    let mut login = route("Autenticação", "Login", HttpMethod::Post, "/auth/login");
    login.body = None;
    let report = save(project.path(), None, &batch(vec![edit, login]), false).unwrap();
    assert_eq!(changes(&report), [Change::Updated; 2]);
    assert!(report.notes[0].contains("api_move"), "{:?}", report.notes);
    let loaded = load_collection(project.path(), "x").unwrap();
    assert_eq!(loaded.requests().count(), 3);
    let login = find_request(&loaded, "Login").unwrap();
    assert!(login.request.body.content.contains("{{password}}"));
    assert!(login.request.tests.contains("status 2xx"));
}

#[test]
fn examples_of_one_route_stay_apart() {
    let project = tempfile::tempdir().unwrap();
    let ok = route("Auth", "Login certo", HttpMethod::Post, "/login");
    let wrong = route("Auth", "Login errado", HttpMethod::Post, "/login");
    let both = batch(vec![ok, wrong]);
    assert_eq!(
        changes(&save(project.path(), None, &both, false).unwrap()),
        [Change::Created; 2]
    );
    assert_eq!(
        changes(&save(project.path(), None, &both, false).unwrap()),
        [Change::Unchanged; 2]
    );

    let mut third = route("Auth", "Login vazio", HttpMethod::Post, "/login");
    let error = save(project.path(), None, &batch(vec![third.clone()]), false).unwrap_err();
    assert!(error.to_string().contains("separate"), "{error}");
    third.separate = true;
    let report = save(project.path(), None, &batch(vec![third]), false).unwrap();
    assert_eq!(changes(&report), [Change::Created]);
}

#[test]
fn imports_only_fill_what_is_empty() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), None, &shop(), false).unwrap();
    let mut login = route("x", "Outro nome", HttpMethod::Post, "/auth/login");
    login.body = Some(RequestBody {
        kind: BodyKind::Json,
        content: "{}".to_owned(),
        ..Default::default()
    });
    login.params = Some(vec![KeyValue {
        name: "a".into(),
        value: "1".into(),
        enabled: true,
    }]);
    let import = Batch {
        existing: Existing::Fill,
        ..batch(vec![login])
    };
    save(project.path(), None, &import, false).unwrap();
    let loaded = load_collection(project.path(), "x").unwrap();
    let login = find_request(&loaded, "Entrar").unwrap();
    assert!(login.request.body.content.contains("email"));
    assert_eq!(login.request.params.len(), 1);
}

#[test]
fn a_dry_run_and_a_failed_batch_write_nothing() {
    let project = tempfile::tempdir().unwrap();
    let report = save(project.path(), None, &shop(), true).unwrap();
    assert_eq!(changes(&report), [Change::Created; 3]);
    let mut bad = shop();
    bad.requests[2].tests = Some("status é 200".to_owned());
    let error = save(project.path(), None, &bad, false)
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("requests[2]: asserção inválida"),
        "{error}"
    );
    assert!(!project.path().join(".kikito").exists());
}

#[test]
fn secret_values_never_reach_the_environment_files() {
    let project = tempfile::tempdir().unwrap();
    let edit = |secret, name: &str, value: &str| Batch {
        environments: vec![EnvironmentEdit {
            name: "Local".to_owned(),
            variables: vec![VariableEdit {
                name: name.to_owned(),
                value: Some(value.to_owned()),
                secret,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    save(
        project.path(),
        None,
        &edit(true, "chave", "valor-marcado"),
        false,
    )
    .unwrap();
    let report = save(
        project.path(),
        None,
        &edit(false, "accessToken", "valor-pelo-nome"),
        false,
    )
    .unwrap();
    assert!(report.notes[0].contains("virou segredo"));
    // A secret stays one, even when the edit forgets to say so.
    save(
        project.path(),
        None,
        &edit(false, "chave", "valor-novo"),
        false,
    )
    .unwrap();
    let text = versioned(project.path());
    assert!(!text.contains("valor-"), "{text}");
    let secrets = load_local_secrets(project.path());
    assert_eq!(secrets.get("local", "chave").unwrap(), "valor-novo");
    let ignore = std::fs::read_to_string(api_root(project.path()).join(".gitignore")).unwrap();
    assert!(ignore.lines().any(|line| line == ".local/"));
}

#[test]
fn an_existing_gitignore_gains_the_local_folder() {
    let project = tempfile::tempdir().unwrap();
    let root = api_root(project.path());
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join(".gitignore"), "*.bak").unwrap();
    save(project.path(), None, &shop(), false).unwrap();
    let ignore = std::fs::read_to_string(root.join(".gitignore")).unwrap();
    assert_eq!(ignore, "*.bak\n.local/\n");
}

#[test]
fn moving_keeps_the_chained_variables_working() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), None, &shop(), false).unwrap();
    let source = || {
        let loaded = load_collection(project.path(), "x").unwrap();
        let base = loaded.base_environment().unwrap();
        base.variable("token")
            .unwrap()
            .from
            .clone()
            .unwrap()
            .request
    };
    let request = Target::Request("POST /auth/login".to_owned());
    relocate(
        project.path(),
        None,
        &request,
        Some("Sessão/Entrada"),
        Some("Login"),
    )
    .unwrap();
    assert_eq!(source(), "sessao/entrada/entrar");
    let folder = Target::Folder("Sessão/Entrada".to_owned());
    relocate(project.path(), None, &folder, Some(""), None).unwrap();
    assert_eq!(source(), "entrada/entrar");
    let error = relocate(
        project.path(),
        None,
        &Target::Folder("Clientes".into()),
        Some("clientes"),
        None,
    );
    assert!(error.unwrap_err().to_string().contains("dentro dela mesma"));
    relocate(
        project.path(),
        None,
        &Target::Collection,
        None,
        Some("Loja nova"),
    )
    .unwrap();
    let loaded = load_collection(project.path(), "x").unwrap();
    assert_eq!(loaded.name, "Loja nova");
    assert_eq!(loaded.requests().count(), 3);
}

#[test]
fn deleting_needs_confirmation_and_goes_to_the_trash() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), None, &shop(), false).unwrap();
    let deletion = Deletion {
        requests: vec!["GET /clientes".to_owned()],
        folders: vec!["Clientes".to_owned()],
        variables: vec![("Base".to_owned(), "password".to_owned())],
        ..Default::default()
    };
    let (items, trash) = delete(project.path(), None, &deletion, false).unwrap();
    assert_eq!(items.len(), 3);
    assert!(trash.is_none());
    assert_eq!(
        load_collection(project.path(), "x")
            .unwrap()
            .requests()
            .count(),
        3
    );

    let (_, trash) = delete(project.path(), None, &deletion, true).unwrap();
    let loaded = load_collection(project.path(), "x").unwrap();
    assert_eq!(loaded.requests().count(), 1);
    assert!(
        loaded
            .base_environment()
            .unwrap()
            .variable("password")
            .is_none()
    );
    assert!(
        load_local_secrets(project.path())
            .get("base", "password")
            .is_none()
    );
    let kept = project
        .path()
        .join(trash.unwrap())
        .join(&loaded.slug)
        .join("clientes");
    assert!(kept.join("buscar-cliente.yaml").is_file());

    assert!(delete(project.path(), None, &Deletion::default(), true).is_err());
    let all = Deletion {
        whole_collection: true,
        ..Default::default()
    };
    delete(project.path(), None, &all, true).unwrap();
    assert!(open(project.path(), None).is_err());
}

#[test]
fn several_collections_must_be_told_apart() {
    let project = tempfile::tempdir().unwrap();
    save(project.path(), Some("Loja"), &shop(), false).unwrap();
    save(
        project.path(),
        Some("Entregas"),
        &batch(vec![route("", "a", HttpMethod::Get, "/a")]),
        false,
    )
    .unwrap();
    assert_eq!(open(project.path(), Some("loja")).unwrap().name, "Loja");
    let error = open(project.path(), None).unwrap_err().to_string();
    assert!(
        error.contains("«Entregas» (entregas), «Loja» (loja)"),
        "{error}"
    );
    assert!(open(project.path(), Some("nada")).is_err());
}

#[test]
fn names_cannot_leave_the_folder() {
    let project = tempfile::tempdir().unwrap();
    let edit = route("../../fora/..", "../con", HttpMethod::Get, "/a");
    let mut other = route("environments", "collection", HttpMethod::Get, "/b");
    other.key = None;
    save(
        project.path(),
        Some("../../x"),
        &batch(vec![edit, other]),
        false,
    )
    .unwrap();
    let loaded = load_collection(project.path(), "x").unwrap();
    assert_eq!(loaded.slug, "x");
    assert_eq!(loaded.requests().count(), 2);
    let entries: Vec<_> = std::fs::read_dir(project.path())
        .unwrap()
        .flatten()
        .collect();
    assert_eq!(entries.len(), 1);
}

#[test]
fn a_link_out_of_the_project_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    save(project.path(), Some("Loja"), &shop(), false).unwrap();
    link_folder(
        outside.path(),
        &api_root(project.path()).join("loja").join("fora"),
    );
    let edit = batch(vec![route("fora", "a", HttpMethod::Get, "/a")]);
    let error = save(project.path(), None, &edit, false)
        .unwrap_err()
        .to_string();
    assert!(error.contains("para fora"), "{error}");
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}

/// Links `link` to the folder `target`; a junction on Windows, which needs no privilege.
#[allow(clippy::disallowed_types)]
fn link_folder(target: &Path, link: &Path) {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[test]
fn the_example_address_never_competes_with_a_real_one() {
    let base_address = |environments: Vec<EnvironmentEdit>, url: &str| {
        let project = tempfile::tempdir().unwrap();
        let batch = Batch {
            requests: vec![RequestEdit {
                url: Some(url.to_owned()),
                ..Default::default()
            }],
            environments,
            ..Default::default()
        };
        let report = save(project.path(), None, &batch, false).unwrap();
        let collection = open(project.path(), None).unwrap();
        let base = collection.base_environment().unwrap();
        let address = base.variable("baseUrl").map(|v| v.value.clone());
        (address, report.notes.len())
    };
    let environment = |name: &str| EnvironmentEdit {
        name: name.to_owned(),
        variables: vec![VariableEdit {
            name: "baseUrl".to_owned(),
            value: Some("http://localhost:5077".to_owned()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let own = Some("http://localhost:5077".to_owned());
    let example = Some("http://localhost:3000".to_owned());
    assert_eq!(base_address(vec![environment("Local")], "/a"), (None, 0));
    assert_eq!(base_address(vec![environment("Base")], "/a"), (own, 0));
    assert_eq!(base_address(Vec::new(), "/a"), (example, 1));
    assert_eq!(base_address(Vec::new(), "{{host}}/a"), (None, 0));
}
