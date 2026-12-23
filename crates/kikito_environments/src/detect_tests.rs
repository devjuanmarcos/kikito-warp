use super::*;

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn find<'a>(detected: &'a [Detected], name: &str) -> &'a Detected {
    detected
        .iter()
        .find(|item| item.service.name == name)
        .unwrap_or_else(|| panic!("{name} não encontrado em {detected:#?}"))
}

fn full_stack() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    write(
        root,
        "infra/docker-compose.yml",
        "services:\n  db:\n    image: postgres:16\n    ports: ['${DB_PORT:-45547}:5432']\n    \
         healthcheck: {test: x}\n  app:\n    build: .\n    ports: ['45000:3000']\n",
    );
    write(
        root,
        "api/package.json",
        r#"{"scripts":{"start:dev":"nest start --watch"},"dependencies":{"@nestjs/core":"11"}}"#,
    );
    write(root, "api/pnpm-lock.yaml", "");
    write(
        root,
        "api/.env",
        "PORT=43012\nDATABASE_URL=postgres://u:segredo@localhost:45547/app\n\
         CORS_ORIGIN=http://localhost:43013\n",
    );
    write(
        root,
        "web/package.json",
        r#"{"scripts":{"dev":"next dev -p 43013"},"dependencies":{"next":"16"}}"#,
    );
    write(
        root,
        "web/.env.local",
        "NEXT_PUBLIC_API_URL=\"http://localhost:43012/api\"\nTOKEN=abc\n",
    );
    folder
}

#[test]
fn finds_database_api_and_front_with_their_links() {
    let folder = full_stack();
    let detected = detect_with(folder.path(), folder.path(), |_| true);

    let database = find(&detected, "db");
    assert_eq!(database.service.port, Some(45547));
    assert_eq!(database.service.ready, Ready::Healthy);
    assert_eq!(database.service.folder, "infra");
    assert_eq!(database.service.variables["DB_PORT"], "{porta}");

    let api = find(&detected, "api");
    assert_eq!(api.service.command, "pnpm run start:dev");
    assert_eq!(api.service.port, Some(43012));
    assert_eq!(api.service.after, ["db"]);
    assert_eq!(
        api.service.variables["CORS_ORIGIN"],
        "http://localhost:{web.porta}"
    );

    let web = find(&detected, "web");
    assert_eq!(web.service.command, "npm run dev -- -p {porta}");
    assert_eq!(web.service.after, ["api"]);
    assert_eq!(
        web.service.variables["NEXT_PUBLIC_API_URL"],
        "http://localhost:{api.porta}/api"
    );

    assert!(!find(&detected, "app").selected);
    environment_from("Local", &detected).validate().unwrap();
}

#[test]
fn never_copies_passwords_or_tokens() {
    let folder = full_stack();
    let detected = detect_with(folder.path(), folder.path(), |_| true);
    let environment = environment_from("Local", &detected);
    let yaml = serde_yaml::to_string(&environment).unwrap();
    assert!(!yaml.contains("segredo"));
    assert!(!yaml.contains("abc"));
}

#[test]
fn leaving_a_service_out_removes_its_links() {
    let folder = full_stack();
    let mut detected = detect_with(folder.path(), folder.path(), |_| true);
    for item in &mut detected {
        item.selected = item.service.name == "web";
    }
    let environment = environment_from("Só o front", &detected);
    environment.validate().unwrap();
    assert!(environment.services[0].after.is_empty());
    assert!(environment.services[0].variables.is_empty());
}

#[test]
fn repeated_ports_get_a_free_one() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        write(
            folder.path(),
            &format!("{name}/package.json"),
            r#"{"scripts":{"dev":"next dev -p 47100"},"dependencies":{"next":"16"}}"#,
        );
    }
    let detected = detect_with(folder.path(), folder.path(), |_| true);
    assert_eq!(find(&detected, "a").service.port, Some(47100));
    let second = find(&detected, "b");
    assert!(second.service.port.unwrap() > 47100);
    assert_eq!(second.note.as_deref(), Some("era 47100, repetida"));
}

#[test]
fn a_port_in_use_is_replaced() {
    let folder = full_stack();
    let detected = detect_with(folder.path(), folder.path(), |port| {
        port != 43012 && port != 43014
    });
    let api = find(&detected, "api");
    assert_eq!(api.service.port, Some(43015));
    assert_eq!(api.note.as_deref(), Some("era 43012, em uso"));
}

#[test]
fn recognizes_the_other_kinds_of_project() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    write(
        root,
        "server/Properties/launchSettings.json",
        "\u{feff}{\"profiles\":{\"http\":{\"applicationUrl\":\"https://localhost:7001;http://localhost:47201\"}}}",
    );
    write(
        root,
        "java/pom.xml",
        "<artifactId>spring-boot-starter</artifactId>",
    );
    write(
        root,
        "java/src/main/resources/application.properties",
        "server.port=47202",
    );
    write(
        root,
        "app/pubspec.yaml",
        "dependencies:\n  flutter:\n    sdk: flutter\n",
    );
    write(
        root,
        "site/package.json",
        r#"{"scripts":{"dev":"vite"},"devDependencies":{"vite":"7"}}"#,
    );
    write(root, "site/vite.config.ts", "server: { port: 47203 }");
    let detected = detect_with(root, root, |_| true);
    assert_eq!(find(&detected, "server").service.port, Some(47201));
    assert_eq!(find(&detected, "java").service.port, Some(47202));
    assert_eq!(find(&detected, "app").service.command, "flutter run");
    let site = &find(&detected, "site").service;
    assert_eq!(site.port, Some(47203));
    assert_eq!(site.command, "npm run dev -- --port {porta}");
}

#[test]
fn reads_every_way_to_publish_a_port() {
    let env = HashMap::from([("PG".to_owned(), "6000".to_owned())]);
    let published = |yaml: &str| {
        let value: Yaml = serde_yaml::from_str(yaml).unwrap();
        published_port(&value, &env).map(|found| (found.port, found.variable))
    };
    assert_eq!(published("'5435:5432'"), Some((5435, None)));
    assert_eq!(published("'127.0.0.1:5435:5432'"), Some((5435, None)));
    assert_eq!(
        published("'${PG:-5435}:5432'"),
        Some((6000, Some("PG".to_owned())))
    );
    assert_eq!(
        published("'127.0.0.1:${OUTRA:-5436}:5432'"),
        Some((5436, Some("OUTRA".to_owned())))
    );
    assert_eq!(
        published("{target: 5432, published: 5437}"),
        Some((5437, None))
    );
    assert_eq!(published("'5432'"), None);
}

#[test]
fn neighbor_folders_are_relative() {
    let root = Path::new("raiz");
    assert_eq!(relative_folder(&root.join("a"), &root.join("a")), "");
    assert_eq!(relative_folder(&root.join("a"), &root.join("a/b")), "b");
    assert_eq!(
        relative_folder(&root.join("a"), &root.join("b/c")),
        "../b/c"
    );
}

#[test]
fn unrecognized_services_start_selected_when_nothing_else_was_found() {
    let folder = tempfile::tempdir().unwrap();
    for name in ["um", "dois"] {
        std::fs::create_dir(folder.path().join(name)).unwrap();
        std::fs::write(
            folder.path().join(name).join("package.json"),
            r#"{"scripts": {"dev": "node server.js"}}"#,
        )
        .unwrap();
    }
    let detected = detect_with(folder.path(), folder.path(), |_| true);
    assert_eq!(detected.len(), 2);
    assert!(detected.iter().all(|item| item.selected));
}
