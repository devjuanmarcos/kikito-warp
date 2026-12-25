use std::io::ErrorKind;
use std::time::Duration;

use mysql::consts::ColumnType;
use mysql::prelude::{Protocol, Queryable};
use mysql::{
    AccessMode, Conn, DriverError, Error, OptsBuilder, QueryResult, SslOpts, Transaction, TxOpts,
    Value,
};
use rustls::crypto::{CryptoProvider, ring};

use crate::connection::{Connection, Tls};
use crate::gate::{Approved, Kind};
use crate::run::{
    CONNECT_TIMEOUT, Column, Failure, Grid, MAX_TABLES, QUERY_SECONDS, Rows, Table, TableColumn,
    insecure_server,
};

/// `ER_QUERY_TIMEOUT` in MySQL and `ER_STATEMENT_TIMEOUT` in MariaDB.
const TIMEOUT_CODES: [u16; 2] = [3024, 1969];
const HEX_BYTES: usize = 64;

pub(crate) fn query(
    connection: &Connection,
    approved: &Approved,
    limit: usize,
) -> Result<Grid, Failure> {
    let mut conn = connect(connection)?;
    let mut transaction = begin(&mut conn, limit + 1)?;
    match approved.kind {
        Kind::Select => {
            // A prepared statement, because the server accepts only one of them at a time.
            let statement = transaction.prep(&approved.sql).map_err(failure)?;
            if statement.num_params() > 0 {
                return Err(Failure::Refused(
                    "A consulta tem parâmetros como ?. Troque por valores.".to_owned(),
                ));
            }
            read(
                transaction.exec_iter(&statement, ()).map_err(failure)?,
                limit,
            )
        }
        Kind::Info => read(
            transaction.query_iter(&approved.sql).map_err(failure)?,
            limit,
        ),
    }
}

fn read<T: Protocol>(
    mut result: QueryResult<'_, '_, '_, T>,
    limit: usize,
) -> Result<Grid, Failure> {
    let kinds: Vec<(String, ColumnType)> = result
        .columns()
        .as_ref()
        .iter()
        .map(|column| (column.name_str().into_owned(), column.column_type()))
        .collect();
    let mut rows = Rows::new(limit);
    for row in result.by_ref() {
        let cells = row
            .map_err(failure)?
            .unwrap()
            .into_iter()
            .zip(&kinds)
            .map(|(value, (_, kind))| cell(value, *kind))
            .collect();
        if !rows.push(cells) {
            break;
        }
    }
    let columns = kinds
        .into_iter()
        .map(|(name, kind)| Column {
            name,
            kind: kind_name(kind),
        })
        .collect();
    Ok(rows.into_grid(columns))
}

pub(crate) fn tables(connection: &Connection) -> Result<Vec<Table>, Failure> {
    let mut conn = connect(connection)?;
    let mut transaction = begin(&mut conn, MAX_TABLES)?;
    transaction
        .query_map(
            "SELECT table_schema, table_name, table_type, table_rows \
             FROM information_schema.tables \
             WHERE table_schema = DATABASE() OR (DATABASE() IS NULL AND table_schema NOT IN \
             ('mysql', 'information_schema', 'performance_schema', 'sys')) \
             ORDER BY table_schema, table_name",
            |(schema, name, kind, rows): (String, String, String, Option<u64>)| {
                let is_view = kind.contains("VIEW");
                Table {
                    schema,
                    name,
                    is_view,
                    rows: rows.filter(|_| !is_view),
                }
            },
        )
        .map_err(failure)
}

pub(crate) fn columns(
    connection: &Connection,
    schema: &str,
    table: &str,
) -> Result<Vec<TableColumn>, Failure> {
    let mut conn = connect(connection)?;
    let mut transaction = begin(&mut conn, MAX_TABLES)?;
    transaction
        .exec_map(
            "SELECT column_name, column_type, is_nullable, column_key \
             FROM information_schema.columns \
             WHERE table_schema = ? AND table_name = ? ORDER BY ordinal_position",
            (schema, table),
            |(name, kind, nullable, key): (String, String, String, String)| TableColumn {
                name,
                kind,
                nullable: nullable == "YES",
                primary_key: key == "PRI",
            },
        )
        .map_err(failure)
}

fn connect(connection: &Connection) -> Result<Conn, Failure> {
    let tls = match connection.tls {
        Tls::Off => None,
        Tls::Verified => {
            // Without a default, rustls panics when more than one provider is compiled in.
            if CryptoProvider::get_default().is_none() {
                let _ = ring::default_provider().install_default();
            }
            Some(SslOpts::default())
        }
    };
    let database = Some(connection.database.as_str()).filter(|name| !name.is_empty());
    let options = OptsBuilder::new()
        .ip_or_hostname(Some(connection.host.as_str()))
        .tcp_port(connection.port)
        .user(Some(connection.user.as_str()))
        .pass(Some(connection.password.reveal()))
        .db_name(database)
        .prefer_socket(false)
        .tcp_connect_timeout(Some(CONNECT_TIMEOUT))
        .read_timeout(Some(Duration::from_secs(QUERY_SECONDS + 5)))
        .write_timeout(Some(CONNECT_TIMEOUT))
        .ssl_opts(tls);
    Conn::new(options).map_err(|error| match error {
        Error::TlsError(_) | Error::DriverError(DriverError::TlsNotSupported) => insecure_server(),
        Error::IoError(_) | Error::DriverError(_) => Failure::Unreachable(connection.address()),
        Error::MySqlError(_)
        | Error::CodecError(_)
        | Error::UrlError(_)
        | Error::FromValueError(_)
        | Error::FromRowError(_) => failure(error),
    })
}

fn begin(conn: &mut Conn, rows: usize) -> Result<Transaction<'_>, Failure> {
    // With an empty mode the server reads quotes and escapes the way the gate did.
    conn.query_drop("SET SESSION sql_mode = ''")
        .map_err(failure)?;
    let milliseconds = QUERY_SECONDS * 1000;
    if conn
        .query_drop(format!("SET SESSION max_execution_time = {milliseconds}"))
        .is_err()
    {
        // MariaDB has its own name for it, in seconds.
        conn.query_drop(format!("SET SESSION max_statement_time = {QUERY_SECONDS}"))
            .map_err(failure)?;
    }
    conn.query_drop(format!("SET SESSION sql_select_limit = {rows}"))
        .map_err(failure)?;
    conn.query_drop("SET SESSION TRANSACTION READ ONLY")
        .map_err(failure)?;
    conn.start_transaction(TxOpts::default().set_access_mode(Some(AccessMode::ReadOnly)))
        .map_err(failure)
}

fn failure(error: Error) -> Failure {
    match error {
        Error::MySqlError(server) if TIMEOUT_CODES.contains(&server.code) => Failure::Timeout,
        Error::MySqlError(server) => Failure::Server(server.message),
        Error::IoError(error)
            if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) =>
        {
            Failure::Timeout
        }
        // These carry the data that was read.
        Error::FromValueError(_) | Error::FromRowError(_) => {
            Failure::Server("a resposta veio em um formato inesperado".to_owned())
        }
        Error::IoError(_)
        | Error::CodecError(_)
        | Error::DriverError(_)
        | Error::UrlError(_)
        | Error::TlsError(_) => Failure::Server(error.to_string()),
    }
}

fn kind_name(kind: ColumnType) -> String {
    let name = format!("{kind:?}")
        .trim_start_matches("MYSQL_TYPE_")
        .to_ascii_lowercase();
    match name.as_str() {
        "tiny" => "tinyint",
        "short" => "smallint",
        "int24" => "mediumint",
        "long" => "int",
        "longlong" => "bigint",
        "newdecimal" => "decimal",
        "var_string" => "varchar",
        "string" => "char",
        "newdate" => "date",
        "blob" => "text/blob",
        other => other,
    }
    .to_owned()
}

fn cell(value: Value, kind: ColumnType) -> Option<String> {
    let is_date = matches!(
        kind,
        ColumnType::MYSQL_TYPE_DATE | ColumnType::MYSQL_TYPE_NEWDATE
    );
    let fraction = |micros: u32| match micros {
        0 => String::new(),
        micros => format!(".{micros:06}"),
    };
    Some(match value {
        Value::NULL => return None,
        Value::Bytes(bytes) => text(bytes),
        Value::Int(number) => number.to_string(),
        Value::UInt(number) => number.to_string(),
        Value::Float(number) => number.to_string(),
        Value::Double(number) => number.to_string(),
        Value::Date(year, month, day, ..) if is_date => format!("{year:04}-{month:02}-{day:02}"),
        Value::Date(year, month, day, hour, minute, second, micros) => format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}{}",
            fraction(micros)
        ),
        Value::Time(negative, days, hours, minutes, seconds, micros) => format!(
            "{}{:02}:{minutes:02}:{seconds:02}{}",
            if negative { "-" } else { "" },
            days * 24 + u32::from(hours),
            fraction(micros)
        ),
    })
}

fn text(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            let bytes = error.as_bytes();
            let shown = &bytes[..bytes.len().min(HEX_BYTES)];
            let cut = if bytes.len() > HEX_BYTES { "…" } else { "" };
            format!("0x{}{cut}", hex::encode(shown))
        }
    }
}

#[cfg(test)]
#[path = "mysql_driver_tests.rs"]
mod tests;
