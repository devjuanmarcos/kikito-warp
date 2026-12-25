use std::net::TcpListener;

use super::*;
use crate::connection::tests::sample;

#[test]
fn a_refused_query_never_reaches_the_network() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut connection = sample("127.0.0.1");
    connection.port = listener.local_addr().unwrap().port();
    for engine in [Engine::Postgres, Engine::MySql] {
        connection.engine = engine;
        let failure = query(&connection, "DELETE FROM pedidos", 10).unwrap_err();
        assert!(matches!(failure, Failure::Refused(_)), "{failure:?}");
        assert!(listener.accept().is_err());
    }
}

#[test]
fn the_server_password_database_is_refused() {
    let mut connection = sample("127.0.0.1");
    connection.engine = Engine::MySql;
    connection.database = "mysql".to_owned();
    assert!(matches!(
        query(&connection, "SELECT * FROM user", 10),
        Err(Failure::Refused(_))
    ));
}

#[test]
fn a_database_that_is_off_says_so_without_the_password() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let mut connection = sample("127.0.0.1");
    connection.port = port;
    for engine in [Engine::Postgres, Engine::MySql] {
        connection.engine = engine;
        let failure = query(&connection, "SELECT 1", 10).unwrap_err();
        assert_eq!(
            failure,
            Failure::Unreachable(format!("127.0.0.1:{port}")),
            "{engine:?}"
        );
        assert!(!failure.to_string().contains("segredo-forte"));
    }
}

#[test]
fn messages_lose_the_password() {
    let secret = Secret::new("segredo-forte".to_owned());
    let failure = Failure::Server("url x:segredo-forte@y".to_owned()).without(&secret);
    assert_eq!(failure.to_string(), "O banco respondeu: url x:***@y");
}

#[test]
fn rows_stop_at_the_limit() {
    let mut rows = Rows::new(2);
    assert!(rows.push(vec![Some("a".to_owned())]));
    assert!(rows.push(vec![None]));
    assert!(!rows.push(vec![Some("c".to_owned())]));
    let grid = rows.into_grid(Vec::new());
    assert_eq!(grid.rows, [vec![Some("a".to_owned())], vec![None]]);
    assert!(grid.more);
}

#[test]
fn an_exact_answer_has_nothing_more() {
    let mut rows = Rows::new(1);
    rows.push(vec![None]);
    assert!(!rows.into_grid(Vec::new()).more);
}

#[test]
fn long_cells_are_cut_between_characters() {
    let mut rows = Rows::new(1);
    rows.push(vec![Some("é".repeat(MAX_CELL_CHARS + 5))]);
    let grid = rows.into_grid(Vec::new());
    let cell = grid.rows[0][0].as_deref().unwrap();
    assert_eq!(cell.chars().count(), MAX_CELL_CHARS + 1);
    assert!(cell.ends_with('…'));
}

#[test]
fn the_preview_of_any_table_name_passes_the_gate() {
    for engine in [Engine::Postgres, Engine::MySql] {
        for name in ["pedidos", "Meus Pedidos", "a\"b", "a`b", "x; DROP TABLE y"] {
            let sql = preview_sql(engine, "loja", name);
            assert!(gate::check(engine, &sql).is_ok(), "{sql}");
        }
    }
    assert_eq!(
        preview_sql(Engine::Postgres, "public", "a\"b"),
        "SELECT * FROM \"public\".\"a\"\"b\" LIMIT 100"
    );
}
