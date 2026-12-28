//! `kikito-browser`: command-line companion of Kikito Terminal.
//!
//! `kikito-browser mcp` runs a Model Context Protocol server over stdio, one process per agent.
//! `kikito-browser claude-status` is a status line for Claude Code that also stores its limits.

// A standalone console process: wall-clock `Instant` and `std::process::Command` (for `docker`)
// are fine here, unlike in the WASM/GUI app the workspace lints target.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]

mod api;
mod api_edit;
mod api_run;
mod arguments;
mod browser;
mod database;
mod designs;
mod docker;
mod environments;
mod guide;
mod kikito;
mod many;
mod mcp;
mod pull_requests;
mod tools;
mod turns;
mod update;

use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => match mcp::serve(io::stdin().lock(), io::stdout()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("kikito-browser mcp: {err}");
                ExitCode::FAILURE
            }
        },
        // Started by the servers that need it, never by hand.
        Some(browser::TEST_BROWSER) => match browser::run_test_browser() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                println!("{err}");
                ExitCode::FAILURE
            }
        },
        Some("claude-status") => match claude_status() {
            Ok(line) => {
                println!("{line}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("kikito-browser claude-status: {err:#}");
                ExitCode::FAILURE
            }
        },
        Some("--version" | "-V") => {
            println!("kikito-browser {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("uso: kikito-browser mcp | claude-status");
            ExitCode::from(2)
        }
    }
}

fn claude_status() -> anyhow::Result<String> {
    let mut input = String::new();
    io::Read::read_to_string(&mut io::stdin(), &mut input)?;
    let folder = kikito_conversation::limits_folder()
        .ok_or_else(|| anyhow::anyhow!("pasta do usuário não encontrada"))?;
    kikito_conversation::record_limits(&folder, &input)
}
