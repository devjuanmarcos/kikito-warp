use super::*;

fn reference(number: u64) -> Reference {
    Reference::parse(&format!("https://github.com/Loja/api/pull/{number}")).unwrap()
}

#[test]
fn links_belong_to_a_project_and_the_folders_inside_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("nova").join("pull-requests.json");
    let project = Path::new("/projetos/loja");
    let changed = Store::update(&path, |store| {
        (
            store.link(&project.join("api"), &reference(1)),
            store.link(project, &reference(1)),
            store.link(project, &reference(2)),
            store.link(Path::new("/projetos/loja-antiga"), &reference(3)),
        )
    });
    assert_eq!(changed.unwrap(), (true, false, true, true));

    let store = Store::load(&path).unwrap();
    let numbers = |store: &Store| -> Vec<u64> {
        let mut numbers: Vec<u64> = store
            .links(project)
            .iter()
            .map(|link| link.number)
            .collect();
        numbers.sort();
        numbers
    };
    assert_eq!(numbers(&store), [1, 2]);

    let removed = Store::update(&path, |store| {
        (
            store.unlink(project, &reference(1)),
            store.unlink(project, &reference(3)),
        )
    });
    assert_eq!(removed.unwrap(), (true, false));
    assert_eq!(numbers(&Store::load(&path).unwrap()), [2]);
}

#[test]
fn an_account_is_remembered_for_the_whole_owner() {
    let mut store = Store::default();
    let api = reference(1).repository;
    let web = Repository {
        owner: "loja".to_owned(),
        name: "web".to_owned(),
        ..api.clone()
    };
    assert_eq!(store.account(&api), None);
    store.set_account(&api, "ana");
    assert_eq!(store.account(&web), Some("ana"));
}

#[test]
fn a_broken_file_is_not_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("pull-requests.json");
    fs::write(&path, "{ quebrado").unwrap();
    assert!(Store::update(&path, |store| store.link(folder.path(), &reference(1))).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ quebrado");
}

#[cfg(unix)]
#[test]
fn a_project_reached_through_a_link_is_the_same_project() {
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().join("loja");
    let shortcut = folder.path().join("atalho");
    fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &shortcut).unwrap();
    let mut store = Store::default();
    store.link(&real, &reference(1));
    assert_eq!(store.links(&shortcut), [reference(1)]);
}
