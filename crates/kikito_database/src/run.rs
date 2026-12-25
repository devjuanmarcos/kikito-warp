use std::fmt;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use instant::Instant;

use crate::connection::{Connection, Engine, Secret};
use crate::{gate, mysql_driver, postgres_driver};

pub const DEFAULT_ROWS: usize = 100;
pub const MAX_ROWS: usize = 1000;
/// Tables listed at most; the filter of the caller only sees these.
pub(crate) const MAX_TABLES: usize = 2000;
/// Bytes of text kept in one answer.
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_CELL_CHARS: usize = 2000;
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
pub(crate) const QUERY_SECONDS: u64 = 15;
/// Covers a server that accepts the connection and never answers.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(40);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: String,
}

/// The answer of one query, as text. `None` is `NULL`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Whether the database had more rows than were read.
    pub more: bool,
    pub elapsed: Duration,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub schema: String,
    pub name: String,
    pub is_view: bool,
    /// The estimate the database keeps; `None` when it has none.
    pub rows: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    pub kind: String,
    pub nullable: bool,
    pub primary_key: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Nothing was sent to the database.
    Refused(String),
    Timeout,
    Unreachable(String),
    Server(String),
}

impl Failure {
    fn without(self, password: &Secret) -> Self {
        match self {
            Self::Refused(text) => Self::Refused(password.scrub(&text)),
            Self::Timeout => Self::Timeout,
            Self::Unreachable(text) => Self::Unreachable(password.scrub(&text)),
            Self::Server(text) => Self::Server(password.scrub(&text)),
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(text) => f.write_str(text),
            Self::Timeout => write!(
                f,
                "A consulta passou de {QUERY_SECONDS} segundos e foi cancelada. Filtre mais ou \
                 use LIMIT."
            ),
            Self::Unreachable(address) => write!(
                f,
                "Não consegui conectar em {address}. O banco está ligado? Você pode iniciar em \
                 Ambientes."
            ),
            Self::Server(text) => write!(f, "O banco respondeu: {text}"),
        }
    }
}

impl std::error::Error for Failure {}

/// Runs one statement that only reads and returns at most `limit` rows.
pub fn query(connection: &Connection, sql: &str, limit: usize) -> Result<Grid, Failure> {
    let limit = limit.clamp(1, MAX_ROWS);
    let approved = gate::check(connection.engine, sql).map_err(Failure::Refused)?;
    if connection.engine == Engine::MySql && connection.database.eq_ignore_ascii_case("mysql") {
        return Err(Failure::Refused(
            "Só leitura: o banco mysql guarda as senhas do servidor, então não leio.".to_owned(),
        ));
    }
    supervised(connection, move |connection| {
        let started = Instant::now();
        let mut grid = match connection.engine {
            Engine::Postgres => postgres_driver::query(connection, &approved, limit),
            Engine::MySql => mysql_driver::query(connection, &approved, limit),
        }?;
        grid.elapsed = started.elapsed();
        Ok(grid)
    })
}

pub fn tables(connection: &Connection) -> Result<Vec<Table>, Failure> {
    supervised(connection, |connection| match connection.engine {
        Engine::Postgres => postgres_driver::tables(connection),
        Engine::MySql => mysql_driver::tables(connection),
    })
}

pub fn columns(
    connection: &Connection,
    schema: &str,
    table: &str,
) -> Result<Vec<TableColumn>, Failure> {
    let (schema, table) = (schema.to_owned(), table.to_owned());
    supervised(connection, move |connection| match connection.engine {
        Engine::Postgres => postgres_driver::columns(connection, &schema, &table),
        Engine::MySql => mysql_driver::columns(connection, &schema, &table),
    })
}

/// The query that shows the first rows of a table.
pub fn preview_sql(engine: Engine, schema: &str, table: &str) -> String {
    let quote = |name: &str| match engine {
        Engine::Postgres => format!("\"{}\"", name.replace('"', "\"\"")),
        Engine::MySql => format!("`{}`", name.replace('`', "``")),
    };
    format!(
        "SELECT * FROM {}.{} LIMIT {DEFAULT_ROWS}",
        quote(schema),
        quote(table)
    )
}

/// Runs `work` on a thread of its own and gives up on it when the server stops answering.
fn supervised<T: Send + 'static>(
    connection: &Connection,
    work: impl FnOnce(&Connection) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    let (sender, receiver) = mpsc::channel();
    let owned = connection.clone();
    thread::Builder::new()
        .name("kikito-banco".to_owned())
        .spawn(move || {
            let _ = sender.send(work(&owned));
        })
        .map_err(|error| Failure::Server(error.to_string()))?;
    match receiver.recv_timeout(TOTAL_TIMEOUT) {
        Ok(result) => result.map_err(|failure| failure.without(&connection.password)),
        Err(RecvTimeoutError::Timeout) => Err(Failure::Timeout),
        Err(RecvTimeoutError::Disconnected) => {
            Err(Failure::Server("a conexão foi interrompida".to_owned()))
        }
    }
}

pub(crate) fn insecure_server() -> Failure {
    Failure::Server(
        "a conexão segura falhou: o servidor não usa TLS ou o certificado não é de uma autoridade \
         conhecida. Se ele não usa TLS e a rede é sua, escreva sslmode=disable na conexão; a \
         senha passa a ir sem proteção."
            .to_owned(),
    )
}

/// Rows read so far, within the limits of one answer.
pub(crate) struct Rows {
    limit: usize,
    bytes: usize,
    rows: Vec<Vec<Option<String>>>,
    more: bool,
}

impl Rows {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            limit,
            bytes: 0,
            rows: Vec::new(),
            more: false,
        }
    }

    /// Keeps the row and tells whether there is room for another one.
    pub(crate) fn push(&mut self, row: Vec<Option<String>>) -> bool {
        if self.rows.len() >= self.limit || self.bytes >= MAX_BYTES {
            self.more = true;
            return false;
        }
        let row: Vec<_> = row.into_iter().map(|cell| cell.map(clip)).collect();
        self.bytes += row.iter().flatten().map(String::len).sum::<usize>();
        self.rows.push(row);
        true
    }

    pub(crate) fn into_grid(self, columns: Vec<Column>) -> Grid {
        Grid {
            columns,
            rows: self.rows,
            more: self.more,
            elapsed: Duration::ZERO,
        }
    }
}

fn clip(cell: String) -> String {
    match cell.char_indices().nth(MAX_CELL_CHARS) {
        Some((end, _)) => format!("{}…", &cell[..end]),
        None => cell,
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
