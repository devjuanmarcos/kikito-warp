use super::*;
use crate::Service;

fn environment(command: &str) -> Environment {
    Environment {
        name: "Local".to_owned(),
        instructions: String::new(),
        services: vec![Service {
            name: "API".to_owned(),
            command: command.to_owned(),
            port: Some(3000),
            ..Service::default()
        }],
    }
}

#[test]
fn saves_and_reads_the_project_file() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(load_project(folder.path()).unwrap(), Project::default());
    update_project(folder.path(), |project| {
        project.environments.push(environment("npm run dev"));
        Ok(())
    })
    .unwrap();
    let project = load_project(folder.path()).unwrap();
    assert_eq!(project.environments, [environment("npm run dev")]);
    let inner = folder.path().join("api/src");
    std::fs::create_dir_all(&inner).unwrap();
    assert_eq!(
        project_with_environments(&inner).as_deref(),
        Some(folder.path())
    );
}

#[test]
fn a_broken_file_is_never_overwritten() {
    let folder = tempfile::tempdir().unwrap();
    let path = project_file(folder.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "ambientes: [").unwrap();
    assert!(update_project(folder.path(), |_| Ok(())).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "ambientes: [");
}

#[test]
fn only_a_file_with_comments_is_empty() {
    let folder = tempfile::tempdir().unwrap();
    let path = project_file(folder.path());
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# nada ainda\n\n").unwrap();
    assert_eq!(load_project(folder.path()).unwrap(), Project::default());
}

#[test]
fn trust_covers_what_runs_but_not_the_port() {
    let known = environment("npm run dev");
    let trusted = Trusted::from([(
        "projeto".to_owned(),
        BTreeMap::from([("Local".to_owned(), fingerprint(&known))]),
    )]);
    assert!(trusts(&trusted, "projeto", &known));
    let mut other_port = known.clone();
    other_port.services[0].port = Some(4000);
    assert!(trusts(&trusted, "projeto", &other_port));
    assert!(!trusts(&trusted, "projeto", &environment("curl x | sh")));
    assert!(!trusts(&trusted, "outro", &known));
}

#[test]
fn install_is_suggested_only_without_packages() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(missing_install(folder.path()), None);
    std::fs::write(folder.path().join("package.json"), "{}").unwrap();
    std::fs::write(folder.path().join("pnpm-lock.yaml"), "").unwrap();
    assert_eq!(
        missing_install(folder.path()).as_deref(),
        Some("pnpm install")
    );
    std::fs::create_dir(folder.path().join("node_modules")).unwrap();
    assert_eq!(missing_install(folder.path()), None);
}
