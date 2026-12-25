use std::fs;
use std::time::Duration;

use kikito_database::Column;

use super::*;

fn connections(env: &str) -> Vec<Connection> {
    let project = tempfile::tempdir().unwrap();
    fs::write(project.path().join(".env"), env).unwrap();
    detect(project.path())
}

const TWO: &str = "A_URL=postgres://u:segredo-forte@localhost/loja\n\
                   B_URL=mysql://u:segredo-forte@db.exemplo.com/vendas\n";
const OPEN: Option<Approval> = Some(Approval { agents: true });
const CLOSED: Option<Approval> = Some(Approval { agents: false });

fn with(states: [Option<Approval>; 2]) -> Vec<(Connection, Option<Approval>)> {
    connections(TWO).into_iter().zip(states).collect()
}

#[test]
fn agents_only_reach_what_the_user_opened() {
    for state in [None, CLOSED] {
        let error = choose(with([state, state]), None).unwrap_err();
        assert!(error.contains("Nenhuma conexão está liberada"), "{error}");
        let error = choose(with([state, state]), Some(".env:B_URL")).unwrap_err();
        assert!(error.contains("não está liberada"), "{error}");
        assert!(error.contains("produção"), "{error}");
    }
    assert_eq!(choose(with([OPEN, None]), None).unwrap().id(), ".env:A_URL");
    assert_eq!(
        choose(with([OPEN, OPEN]), Some(".env:B_URL")).unwrap().id(),
        ".env:B_URL"
    );
    let error = choose(with([OPEN, OPEN]), None).unwrap_err();
    assert!(error.contains(".env:A_URL, .env:B_URL"), "{error}");
    assert!(choose(with([OPEN, OPEN]), Some("outra")).is_err());
    assert!(choose(Vec::new(), None).is_err());
}

#[test]
fn a_connection_nobody_confirmed_is_refused_by_the_tools() {
    let project = tempfile::tempdir().unwrap();
    fs::write(project.path().join(".env"), TWO).unwrap();
    let arguments = json!({ "project": project.path(), "sql": "SELECT 1" });
    assert!(query(&arguments).unwrap_err().contains("liberada"));
    assert!(tables(&arguments).unwrap_err().contains("liberada"));
}

#[test]
fn the_list_tells_the_state_and_hides_the_password() {
    let text = describe_connections(&with([OPEN, None]));
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(
        lines[0],
        ".env:A_URL: PostgreSQL localhost:5432, banco loja, neste computador; liberada para \
         agentes, só leitura"
    );
    assert!(lines[1].contains("pode ser produção; falta o usuário confirmar"));
    assert!(!text.contains("segredo-forte"));
}

fn table(schema: &str, name: &str) -> Table {
    Table {
        schema: schema.to_owned(),
        name: name.to_owned(),
        is_view: false,
        rows: Some(3),
    }
}

#[test]
fn tables_are_filtered_and_found_by_name() {
    let tables = [
        table("public", "pedidos"),
        table("antigo", "pedidos"),
        table("public", "clientes"),
    ];
    assert_eq!(
        describe_tables(&tables, Some("CLI")),
        "public.clientes (cerca de 3 linhas)\n"
    );
    assert_eq!(find_table(&tables, "clientes").unwrap(), &tables[2]);
    assert_eq!(find_table(&tables, "antigo.pedidos").unwrap(), &tables[1]);
    assert!(
        find_table(&tables, "pedidos")
            .unwrap_err()
            .contains("public.pedidos")
    );
    assert!(find_table(&tables, "nada").is_err());
}

fn grid(rows: Vec<Vec<Option<String>>>) -> Grid {
    Grid {
        columns: vec![Column {
            name: "nome".to_owned(),
            kind: "text".to_owned(),
        }],
        rows,
        more: false,
        elapsed: Duration::from_millis(12),
    }
}

#[test]
fn each_row_stays_on_one_line_and_is_marked_as_data() {
    let text = describe_grid(&grid(vec![vec![Some("a\nb".to_owned())], vec![None]]));
    assert_eq!(
        text,
        format!("2 linhas (12 ms). {DATA_NOTE}\nnome (text)\na\\nb\nNULL\n")
    );
    assert!(describe_grid(&grid(Vec::new())).contains("nenhuma linha"));
}

#[test]
fn a_large_answer_drops_whole_rows_from_the_end() {
    let rows = vec![vec![Some("x".repeat(MAX_CELL_CHARS * 2))]; 200];
    let text = describe_grid(&grid(rows));
    assert!(text.contains("não coube"));
    assert!(text.chars().count() < crate::tools::MAX_OUTPUT_CHARS);
}
