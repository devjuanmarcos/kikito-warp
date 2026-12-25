use super::*;

/// The connections of a project with these files.
fn detect_in(files: &[(&str, &str)]) -> Vec<Connection> {
    let project = tempfile::tempdir().unwrap();
    for (name, text) in files {
        let path = project.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    detect(project.path())
}

#[track_caller]
fn only(files: &[(&str, &str)]) -> Connection {
    let mut found = detect_in(files);
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

#[test]
fn a_url_is_read_part_by_part() {
    let found = only(&[(
        "api/.env",
        "PORT=3000\nDATABASE_URL=\"postgresql://loja:s%40nha%23@localhost:5433/loja?schema=public\"\n",
    )]);
    assert_eq!(found.id(), "api/.env:DATABASE_URL");
    assert_eq!(found.engine, Engine::Postgres);
    assert_eq!(found.address(), "localhost:5433");
    assert_eq!((found.user.as_str(), found.title()), ("loja", "loja"));
    assert_eq!(found.password.reveal(), "s@nha#");
    assert_eq!(found.tls, Tls::Off);
}

#[test]
fn schemes_and_default_ports_are_recognized() {
    for (url, engine, port) in [
        ("postgres://u:p@localhost/x", Engine::Postgres, 5432),
        (
            "postgresql+asyncpg://u:p@localhost/x",
            Engine::Postgres,
            5432,
        ),
        ("mysql://u:p@localhost/x", Engine::MySql, 3306),
        ("mysql+pymysql://u:p@localhost/x", Engine::MySql, 3306),
        ("mariadb://u:p@localhost/x", Engine::MySql, 3306),
    ] {
        let found = only(&[(".env", &format!("export BANCO={url}"))]);
        assert_eq!((found.engine, found.port), (engine, port), "{url}");
    }
}

#[test]
fn split_variables_make_one_connection() {
    let found = only(&[(
        ".env",
        "DB_CONNECTION=mysql\nDB_HOST=127.0.0.1\nDB_PORT=3307\nDB_DATABASE=loja\n\
         DB_USERNAME=raiz\nDB_PASSWORD='a b${c}' # local\n",
    )]);
    assert_eq!(found.id(), ".env:DB_HOST");
    assert_eq!(found.engine, Engine::MySql);
    assert_eq!(found.address(), "127.0.0.1:3307");
    assert_eq!(found.database, "loja");
    assert_eq!(found.password.reveal(), "a b${c}");

    let found = only(&[(".env", "PGHOST=localhost\nPGUSER=u\nPGDATABASE=x\n")]);
    assert_eq!((found.engine, found.port), (Engine::Postgres, 5432));

    let found = only(&[(".env", "DB_HOST=localhost\nDB_PORT=5432\nDB_USER=u\n")]);
    assert_eq!(found.engine, Engine::Postgres);
}

#[test]
fn variables_of_the_same_file_are_expanded() {
    let found = only(&[(
        ".env",
        "SENHA=abc\nBASE=${NOME:-loja}\nDATABASE_URL=postgres://u:${SENHA}@localhost/${BASE}\n",
    )]);
    assert_eq!(found.password.reveal(), "abc");
    assert_eq!(found.database, "loja");
}

#[test]
fn what_cannot_be_trusted_or_understood_is_left_out() {
    for text in [
        "DATABASE_URL=postgres://u:${FALTA}@localhost/x",
        "A=${B}\nB=${A}\nDATABASE_URL=postgres://u:${A}@localhost/x",
        "DATABASE_URL=postgres://u:p@localhost/x?host=db.exemplo.com",
        "DATABASE_URL=postgres://u:p@localhost/x?hostaddr=10.0.0.1",
        "DATABASE_URL=mysql://u:p@localhost/x?socket=/tmp/mysql.sock",
        "DATABASE_URL=postgres://u:p@a,b/x",
        "DATABASE_URL=sqlite://dados.db",
        "DATABASE_URL=mongodb://u:p@localhost/x",
        "DATABASE_URL=file:./dev.db",
        "# DATABASE_URL=postgres://u:p@localhost/x",
        "DB_CONNECTION=sqlite\nDB_HOST=localhost\nDB_USER=u",
        "DB_HOST=localhost\nDB_USER=u",
        "DB_HOST=localhost\nDB_PORT=abc\nDB_USER=u",
    ] {
        assert_eq!(detect_in(&[(".env", text)]), [], "{text}");
    }
    let example = "DATABASE_URL=postgres://u:p@localhost/x";
    assert_eq!(detect_in(&[(".env.example", example)]), []);
    assert_eq!(detect_in(&[("node_modules/x/.env", example)]), []);
}

#[test]
fn remote_addresses_ask_for_encryption() {
    let remote = |query: &str| {
        let url = format!("DATABASE_URL=postgres://u:p@db.exemplo.com/x{query}");
        only(&[(".env", &url)]).tls
    };
    assert_eq!(remote(""), Tls::Verified);
    assert_eq!(remote("?sslmode=prefer"), Tls::Verified);
    assert_eq!(remote("?sslmode=require"), Tls::Verified);
    assert_eq!(remote("?sslmode=disable"), Tls::Off);
}

#[test]
fn the_same_database_in_two_files_appears_once() {
    let url = "DATABASE_URL=postgres://u:p@localhost/x";
    let found = only(&[(".env", url), (".env.local", url)]);
    assert_eq!(found.file, ".env");

    let found = detect_in(&[(".env", url), (".env.production", url)]);
    assert_eq!(found.len(), 2);
    assert!(found[1].may_be_production());
}

#[test]
fn a_container_name_becomes_its_published_port() {
    let env = "PORTA=5440\nDATABASE_URL=postgres://u:p@db:5432/x";
    for ports in [
        "      - \"${PORTA:-5439}:5432\"",
        "      - \"127.0.0.1:5440:5432/tcp\"",
        "      - target: 5432\n        published: 5440",
    ] {
        let compose = format!("services:\n  db:\n    image: postgres:16\n    ports:\n{ports}\n");
        let found = only(&[("api/.env", env), ("docker-compose.yml", &compose)]);
        assert_eq!(found.address(), "127.0.0.1:5440", "{ports}");
        assert!(found.is_local());
    }
}

#[test]
fn a_container_without_a_published_port_is_not_local() {
    let env = "DATABASE_URL=postgres://u:p@db:5432/x";
    let compose = "services:\n  db:\n    image: postgres:16\n    ports:\n      - \"5432\"\n";
    let found = only(&[(".env", env), ("compose.yml", compose)]);
    assert_eq!(found.address(), "db:5432");
    assert!(!found.is_local());
    assert!(!only(&[(".env", env)]).is_local());
}

#[test]
fn percent_signs_that_are_not_codes_stay() {
    assert_eq!(percent_decode("a%zz%4"), Some("a%zz%4".to_owned()));
    assert_eq!(percent_decode("%C3%A7"), Some("ç".to_owned()));
    assert_eq!(percent_decode("%ff"), None);
}
