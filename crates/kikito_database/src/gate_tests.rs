use super::*;

#[track_caller]
fn accepts(engine: Engine, sql: &str) -> Approved {
    check(engine, sql).unwrap_or_else(|reason| panic!("{sql}\n{reason}"))
}

#[track_caller]
fn refuses(engine: Engine, sql: &str) -> String {
    match check(engine, sql) {
        Ok(approved) => panic!("accepted: {approved:?}"),
        Err(reason) => reason,
    }
}

#[test]
fn everyday_queries_are_accepted_in_postgres() {
    for sql in [
        "SELECT 1",
        "select * from pedidos limit 5000;",
        "SELECT id, total FROM public.pedidos WHERE criado_em > now() - interval '7 days'",
        "WITH recentes AS (SELECT * FROM pedidos ORDER BY id DESC LIMIT 10) \
         SELECT count(*) FROM recentes",
        "SELECT status, count(*) FROM pedidos GROUP BY status HAVING count(*) > 1 ORDER BY 2 DESC",
        "SELECT * FROM a JOIN b USING (id) LEFT JOIN LATERAL (SELECT 1) c ON true",
        "SELECT dados->>'nome', dados @> '{\"a\":1}' FROM eventos",
        "SELECT * FROM generate_series(1, 10) AS n",
        "SELECT row_number() OVER (PARTITION BY cliente_id ORDER BY id) FROM pedidos",
        "SELECT pg_catalog.lower(nome)::text FROM clientes",
        "SELECT 1 UNION ALL SELECT 2",
        "VALUES (1, 'a'), (2, 'b')",
        "SELECT 'DROP TABLE x; DELETE FROM y'",
        "-- comentário\nSELECT 1 -- fim",
        "SELECT * FROM \"public\".\"pedidos\" LIMIT 100",
    ] {
        assert_eq!(accepts(Engine::Postgres, sql).kind, Kind::Select, "{sql}");
    }
}

#[test]
fn everyday_queries_are_accepted_in_mysql() {
    for sql in [
        "SELECT 1",
        "SELECT * FROM `loja`.`pedidos` LIMIT 100",
        "SELECT * FROM pedidos LIMIT 10, 50",
        "SELECT * FROM pedidos",
        "SELECT IFNULL(nome, 'x'), DATE_FORMAT(criado_em, '%Y-%m') FROM clientes",
        "SELECT GROUP_CONCAT(nome) FROM clientes GROUP BY cidade",
        "WITH r AS (SELECT * FROM pedidos) SELECT COUNT(*) FROM r",
    ] {
        assert_eq!(accepts(Engine::MySql, sql).kind, Kind::Select, "{sql}");
    }
}

#[test]
fn information_statements_are_accepted() {
    for sql in [
        "EXPLAIN SELECT * FROM pedidos",
        "EXPLAIN (VERBOSE, COSTS) SELECT 1",
        "SHOW server_version",
        "SHOW TIME ZONE",
    ] {
        assert_eq!(accepts(Engine::Postgres, sql).kind, Kind::Info, "{sql}");
    }
    for sql in [
        "SHOW TABLES",
        "SHOW DATABASES",
        "SHOW COLUMNS FROM pedidos",
        "SHOW CREATE TABLE pedidos",
        "DESCRIBE pedidos",
        "EXPLAIN SELECT * FROM pedidos",
    ] {
        assert_eq!(accepts(Engine::MySql, sql).kind, Kind::Info, "{sql}");
    }
}

#[test]
fn anything_that_writes_is_refused() {
    for sql in [
        "INSERT INTO pedidos VALUES (1)",
        "UPDATE pedidos SET total = 0",
        "DELETE FROM pedidos",
        "DROP TABLE pedidos",
        "TRUNCATE pedidos",
        "ALTER TABLE pedidos ADD COLUMN x int",
        "CREATE TABLE x (id int)",
        "CREATE TABLE x AS SELECT 1",
        "GRANT ALL ON pedidos TO x",
        "SET search_path = x",
        "BEGIN",
        "COMMIT",
        "CALL limpar()",
        "EXPLAIN DELETE FROM pedidos",
        "EXPLAIN ANALYZE DELETE FROM pedidos",
        "",
        "   ",
    ] {
        refuses(Engine::Postgres, sql);
        refuses(Engine::MySql, sql);
    }
}

#[test]
fn writes_hidden_in_a_read_are_refused_in_postgres() {
    for sql in [
        "WITH x AS (DELETE FROM pedidos RETURNING *) SELECT * FROM x",
        "WITH x AS (INSERT INTO pedidos VALUES (1) RETURNING *) SELECT * FROM x",
        "WITH x AS (UPDATE pedidos SET total = 0 RETURNING *) SELECT * FROM x",
        "WITH x AS (SELECT 1) DELETE FROM pedidos",
        "SELECT * INTO copia FROM pedidos",
        "SELECT * FROM pedidos FOR UPDATE",
        "SELECT * FROM (SELECT * FROM pedidos FOR SHARE) x",
        "SELECT 1; DELETE FROM pedidos",
        "SELECT 1; SELECT 2",
        "COPY pedidos TO PROGRAM 'sh'",
        "COPY (SELECT 1) TO '/tmp/x'",
        "DO $$ BEGIN DELETE FROM pedidos; END $$",
        "EXPLAIN ANALYZE SELECT 1",
        "EXPLAIN (ANALYZE) SELECT 1",
        "EXPLAIN (ANALYZE true, VERBOSE) SELECT 1",
        "EXPLAIN (FORMAT JSON) SELECT 1",
        "SHOW ALL",
        "SHOW primary_conninfo",
        "SHOW app.chave",
        "SELECT 1\0",
    ] {
        refuses(Engine::Postgres, sql);
    }
}

#[test]
fn writes_hidden_in_a_read_are_refused_in_mysql() {
    for sql in [
        "SELECT * FROM pedidos INTO OUTFILE '/tmp/x'",
        "SELECT * INTO OUTFILE '/tmp/x' FROM pedidos",
        "SELECT 1 INTO @a",
        "SELECT @a := 1",
        "SELECT * FROM pedidos FOR UPDATE",
        "SELECT /*!50000 SLEEP(10) */ 1",
        "SELECT /*M! SLEEP(10) */ 1",
        "SELECT /*+ MAX_EXECUTION_TIME(0) */ 1",
        "SELECT 1; DROP TABLE pedidos",
        "SHOW GRANTS",
        "SHOW VARIABLES",
        "SHOW CREATE TABLE mysql.user",
        "SELECT * FROM mysql.user",
        "SELECT * FROM `mysql`.`user`",
        "LOAD DATA INFILE 'x' INTO TABLE pedidos",
    ] {
        refuses(Engine::MySql, sql);
    }
}

#[test]
fn functions_outside_the_list_are_refused_wherever_they_are() {
    for sql in [
        "SELECT pg_sleep(100)",
        "SELECT pg_read_file('/etc/passwd')",
        "SELECT set_config('transaction_read_only', 'off', true)",
        "SELECT nextval('pedidos_id_seq')",
        "SELECT pg_terminate_backend(1)",
        "SELECT lo_import('/etc/passwd')",
        "SELECT pg_advisory_lock(1)",
        "SELECT query_to_xml('delete from x', true, true, '')",
        "SELECT minha_funcao()",
        "SELECT public.lower('x')",
        "SELECT \"Lower\"('x')",
        "SELECT * FROM dblink('host=x', 'select 1') AS t(a int)",
        "SELECT * FROM pg_ls_dir('/')",
        "SELECT * FROM a, LATERAL pg_ls_dir('/') b",
        "SELECT 1 WHERE pg_sleep(1) IS NULL",
        "SELECT 1 ORDER BY pg_sleep(1)",
        "SELECT CASE WHEN true THEN pg_sleep(1) END",
        "SELECT count(*) FILTER (WHERE pg_sleep(1) IS NULL)",
        "SELECT lower(pg_read_file('x'))",
        "WITH x AS (SELECT pg_sleep(1)) SELECT * FROM x",
        "SELECT 1 LIMIT pg_sleep(1)",
        "EXPLAIN SELECT pg_sleep(1)",
    ] {
        refuses(Engine::Postgres, sql);
    }
    for sql in [
        "SELECT SLEEP(100)",
        "SELECT BENCHMARK(1000000, MD5('x'))",
        "SELECT LOAD_FILE('/etc/passwd')",
        "SELECT GET_LOCK('x', 10)",
        "SELECT * FROM pedidos WHERE id = SLEEP(1)",
    ] {
        refuses(Engine::MySql, sql);
    }
    assert!(refuses(Engine::Postgres, "SELECT pg_sleep(1)").contains("função pg_sleep"));
}

#[test]
fn relations_with_passwords_are_refused() {
    for sql in [
        "SELECT * FROM pg_shadow",
        "SELECT * FROM pg_catalog.pg_authid",
        "SELECT * FROM PG_AUTHID",
        "SELECT (SELECT rolpassword FROM pg_authid LIMIT 1)",
        "SELECT * FROM pg_settings",
    ] {
        refuses(Engine::Postgres, sql);
    }
}

#[test]
fn a_large_limit_is_refused_only_where_it_beats_the_session() {
    for sql in [
        "SELECT * FROM pedidos LIMIT 1001",
        "SELECT * FROM pedidos LIMIT 0, 100000",
        "(SELECT * FROM pedidos LIMIT 100000)",
    ] {
        assert!(refuses(Engine::MySql, sql).contains("1000"), "{sql}");
    }
    accepts(Engine::MySql, "SELECT * FROM pedidos LIMIT 1000");
}

#[test]
fn a_setting_is_written_again_without_what_came_along() {
    assert_eq!(
        accepts(Engine::Postgres, "SHOW   Search_Path;").sql,
        "SHOW search_path"
    );
}

#[test]
fn very_long_or_deep_sql_is_refused_without_crashing() {
    refuses(
        Engine::Postgres,
        &format!("SELECT '{}'", "x".repeat(30_000)),
    );
    let deep = format!("SELECT {}1{}", "(".repeat(5_000), ")".repeat(5_000));
    refuses(Engine::Postgres, &deep);
}
