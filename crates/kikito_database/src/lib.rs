//! Read-only access to the databases a project already uses, found in its `.env` files.
//!
//! Three independent barriers keep it read-only: the SQL is parsed and refused when in doubt, the
//! transaction is opened as `READ ONLY`, and time and rows are limited. Everything here blocks; run
//! it off the UI thread.

mod approval;
mod connection;
mod detect;
mod gate;
mod mysql_driver;
mod postgres_driver;
mod run;

pub use approval::{Approval, approval, approve, forget};
pub use connection::{Connection, Engine};
pub use detect::detect;
pub use run::{
    Column, DEFAULT_ROWS, Failure, Grid, MAX_ROWS, Table, TableColumn, columns, preview_sql, query,
    tables,
};
