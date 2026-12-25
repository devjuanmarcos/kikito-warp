use std::fs;
use std::time::Duration;

use kikito_database::detect;

use super::*;

fn connection(file: &str, host: &str) -> Connection {
    let project = tempfile::tempdir().unwrap();
    let url = format!("DATABASE_URL=postgres://loja:segredo@{host}/loja");
    fs::write(project.path().join(file), url).unwrap();
    detect(project.path()).remove(0)
}

fn table(name: &str, rows: Option<u64>, is_view: bool) -> Table {
    Table {
        schema: "public".to_owned(),
        name: name.to_owned(),
        is_view,
        rows,
    }
}

fn grid(rows: Vec<Vec<Option<String>>>) -> Grid {
    Grid {
        columns: ["id", "nome"]
            .map(|name| Column {
                name: name.to_owned(),
                kind: "text".to_owned(),
            })
            .to_vec(),
        rows,
        more: true,
        elapsed: Duration::from_millis(12),
    }
}

#[test]
fn a_card_tells_where_the_database_is_and_what_was_allowed() {
    let texts = |connection: &Connection, approval| -> Vec<&str> {
        tags_of(connection, approval)
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    };
    let local = connection(".env", "localhost");
    assert_eq!(texts(&local, None), ["Neste computador", "Falta confirmar"]);
    assert_eq!(
        texts(&local, Some(Approval { agents: true })),
        ["Neste computador", "Só leitura", "Agentes consultam"]
    );
    assert_eq!(
        texts(&connection(".env", "db.exemplo.com"), None),
        ["Fora deste computador", "Falta confirmar"]
    );
    assert_eq!(
        texts(&connection(".env.production", "localhost"), None),
        ["Neste computador", "Arquivo de produção", "Falta confirmar"]
    );
}

#[test]
fn tables_show_their_size_and_follow_the_filter() {
    let tables = [
        table("pedidos", Some(1_234_567), false),
        table("resumo", None, true),
        table("novos", None, false),
    ];
    assert_eq!(size_of(&tables[0]).as_deref(), Some("≈ 1.234.567"));
    assert_eq!(size_of(&tables[1]).as_deref(), Some("visão"));
    assert_eq!(size_of(&tables[2]), None);
    assert_eq!(filtered(&tables, " PED "), [&tables[0]]);
    assert_eq!(filtered(&tables, "").len(), 3);
    assert_eq!(thousands(0), "0");
    assert_eq!(thousands(1000), "1.000");
}

#[test]
fn the_copied_result_has_one_line_per_row() {
    let grid = grid(vec![
        vec![Some("1".to_owned()), Some("a\nb\tc".to_owned())],
        vec![Some("2".to_owned()), None],
    ]);
    assert_eq!(as_text(&grid), "id\tnome\n1\ta b c\n2\t");
    assert_eq!(summary(&grid), "2 linhas · há mais · 12 ms");
}

#[test]
fn columns_fit_their_text_within_limits() {
    let grid = grid(vec![vec![Some("1".to_owned()), Some("x".repeat(500))]]);
    assert_eq!(column_widths(&grid), [CELL_WIDTHS.0, CELL_WIDTHS.1]);
}
