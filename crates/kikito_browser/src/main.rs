//! `kikito-browser`: command-line companion of Kikito Terminal.
//!
//! `kikito-browser mcp` runs a Model Context Protocol server over stdio, one process per agent.

// A standalone console process: wall-clock `Instant` and `std::process::Command` (for `docker`)
// are fine here, unlike in the WASM/GUI app the workspace lints target.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod api;
mod browser;
mod designs;
mod docker;
mod environments;
mod kikito;
mod mcp;
mod tools;
mod update;

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => {
            let stdin = io::stdin();
            let stdout = io::stdout();
            match mcp::serve(stdin.lock(), stdout.lock()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("kikito-browser mcp: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("--version" | "-V") => {
            println!("kikito-browser {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("uso: kikito-browser mcp");
            ExitCode::from(2)
        }
    }
}
