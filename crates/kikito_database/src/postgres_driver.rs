use std::time::Duration;

use instant::Instant;
use postgres::config::SslMode;
use postgres::error::SqlState;
use postgres::{Client, Config, NoTls, Row, SimpleQueryMessage, Transaction};
use rustls::crypto::ring;
use rustls::{ClientConfig, RootCertStore};
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::connection::{Connection, Tls};
use crate::gate::{Approved, Kind};
use crate::run::{
    CONNECT_TIMEOUT, Column, Failure, Grid, MAX_TABLES, QUERY_SECONDS, Rows, Table, TableColumn,
    insecure_server,
};

const BATCH_ROWS: usize = 100;

pub(crate) fn query(
    connection: &Connection,
    approved: &Approved,
    limit: usize,
) -> Result<Grid, Failure> {
    let mut client = connect(connection)?;
    let mut transaction = begin(&mut client)?;
    match approved.kind {
        Kind::Select => select(&mut transaction, &approved.sql, limit),
        Kind::Info => info(&mut transaction, &approved.sql, limit),
    }
}

/// Reads through a cursor, which the server only opens for a query and never for a write.
fn select(transaction: &mut Transaction, sql: &str, limit: usize) -> Result<Grid, Failure> {
    let deadline = Instant::now() + Duration::from_secs(QUERY_SECONDS);
    let statement = transaction.prepare(sql).map_err(failure)?;
    if !statement.params().is_empty() {
        return Err(Failure::Refused(
            "A consulta tem parâmetros como $1. Troque por valores.".to_owned(),
        ));
    }
    let columns = statement
        .columns()
        .iter()
        .map(|column| Column {
            name: column.name().to_owned(),
            kind: column.type_().name().to_owned(),
        })
        .collect();
    let declare = format!("DECLARE kikito NO SCROLL CURSOR FOR {sql}");
    transaction
        .execute(declare.as_str(), &[])
        .map_err(failure)?;
    let mut rows = Rows::new(limit);
    'batches: loop {
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        let mut received = 0;
        let fetch = format!("FETCH FORWARD {} FROM kikito", BATCH_ROWS.min(limit + 1));
        for message in transaction.simple_query(&fetch).map_err(failure)? {
            if let SimpleQueryMessage::Row(row) = message {
                received += 1;
                let cells = (0..row.len())
                    .map(|index| row.try_get(index).ok().flatten().map(str::to_owned))
                    .collect();
                if !rows.push(cells) {
                    break 'batches;
                }
            }
        }
        if received == 0 {
            break;
        }
    }
    Ok(rows.into_grid(columns))
}

fn info(transaction: &mut Transaction, sql: &str, limit: usize) -> Result<Grid, Failure> {
    let answer = transaction.query(sql, &[]).map_err(failure)?;
    let columns = answer.first().map_or_else(Vec::new, |row| {
        row.columns()
            .iter()
            .map(|column| Column {
                name: column.name().to_owned(),
                kind: column.type_().name().to_owned(),
            })
            .collect()
    });
    let mut rows = Rows::new(limit);
    for row in &answer {
        let cells = (0..row.len())
            .map(|index| row.try_get::<_, Option<String>>(index).ok().flatten())
            .collect();
        if !rows.push(cells) {
            break;
        }
    }
    Ok(rows.into_grid(columns))
}

pub(crate) fn tables(connection: &Connection) -> Result<Vec<Table>, Failure> {
    let mut client = connect(connection)?;
    let mut transaction = begin(&mut client)?;
    let sql = format!(
        "SELECT n.nspname::text, c.relname::text, c.relkind IN ('v', 'm'), c.reltuples::bigint \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND NOT c.relispartition \
         AND n.nspname NOT IN ('pg_catalog', 'information_schema') \
         AND n.nspname NOT LIKE 'pg\\_%' \
         ORDER BY n.nspname <> 'public', 1, 2 LIMIT {MAX_TABLES}"
    );
    let rows = transaction.query(sql.as_str(), &[]).map_err(failure)?;
    rows.iter()
        .map(|row| table_from(row).map_err(failure))
        .collect()
}

fn table_from(row: &Row) -> Result<Table, postgres::Error> {
    let is_view: bool = row.try_get(2)?;
    let estimate: i64 = row.try_get(3)?;
    Ok(Table {
        schema: row.try_get(0)?,
        name: row.try_get(1)?,
        is_view,
        // -1 means the table was never analyzed.
        rows: u64::try_from(estimate).ok().filter(|_| !is_view),
    })
}

pub(crate) fn columns(
    connection: &Connection,
    schema: &str,
    table: &str,
) -> Result<Vec<TableColumn>, Failure> {
    let mut client = connect(connection)?;
    let mut transaction = begin(&mut client)?;
    let rows = transaction
        .query(
            "SELECT a.attname::text, pg_catalog.format_type(a.atttypid, a.atttypmod), \
             NOT a.attnotnull, \
             EXISTS (SELECT 1 FROM pg_catalog.pg_index i WHERE i.indrelid = c.oid \
             AND i.indisprimary AND a.attnum = ANY (i.indkey)) \
             FROM pg_catalog.pg_attribute a \
             JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = $1::text AND c.relname = $2::text \
             AND a.attnum > 0 AND NOT a.attisdropped ORDER BY a.attnum",
            &[&schema, &table],
        )
        .map_err(failure)?;
    rows.iter()
        .map(|row| column_from(row).map_err(failure))
        .collect()
}

fn column_from(row: &Row) -> Result<TableColumn, postgres::Error> {
    Ok(TableColumn {
        name: row.try_get(0)?,
        kind: row.try_get(1)?,
        nullable: row.try_get(2)?,
        primary_key: row.try_get(3)?,
    })
}

fn connect(connection: &Connection) -> Result<Client, Failure> {
    let mut config = Config::new();
    config
        .host(&connection.host)
        .port(connection.port)
        .user(&connection.user)
        .password(connection.password.reveal())
        .application_name("Kikito Terminal")
        .connect_timeout(CONNECT_TIMEOUT);
    if !connection.database.is_empty() {
        config.dbname(&connection.database);
    }
    let client = match connection.tls {
        Tls::Off => {
            config.ssl_mode(SslMode::Disable);
            config.connect(NoTls)
        }
        Tls::Verified => {
            config.ssl_mode(SslMode::Require);
            config.connect(certificate_check()?)
        }
    };
    client.map_err(|error| {
        if error.as_db_error().is_some() {
            failure(error)
        } else if error.to_string().contains("TLS") {
            insecure_server()
        } else {
            Failure::Unreachable(connection.address())
        }
    })
}

fn certificate_check() -> Result<MakeRustlsConnect, Failure> {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = ClientConfig::builder_with_provider(ring::default_provider().into())
        .with_safe_default_protocol_versions()
        .map_err(|error| Failure::Server(error.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(MakeRustlsConnect::new(config))
}

/// The settings go inside the transaction because connection poolers refuse startup options.
fn begin(client: &mut Client) -> Result<Transaction<'_>, Failure> {
    let mut transaction = client
        .build_transaction()
        .read_only(true)
        .start()
        .map_err(failure)?;
    transaction
        .batch_execute(&format!(
            "SET LOCAL statement_timeout = '{QUERY_SECONDS}s'; \
             SET LOCAL standard_conforming_strings = on"
        ))
        .map_err(failure)?;
    Ok(transaction)
}

fn failure(error: postgres::Error) -> Failure {
    let Some(server) = error.as_db_error() else {
        return Failure::Server(error.to_string());
    };
    if *server.code() == SqlState::QUERY_CANCELED {
        return Failure::Timeout;
    }
    let mut text = server.message().to_owned();
    if let Some(hint) = server.hint() {
        text.push_str(". ");
        text.push_str(hint);
    }
    Failure::Server(text)
}
