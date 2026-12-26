#![forbid(unsafe_code)]

mod bench;
mod doctor;
mod query;
mod scan;
mod service;

use clap::{Parser, Subcommand};
use std::process::ExitCode;

/// Finds files by name.
#[derive(Parser)]
#[command(name = "winfinite", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Search for files
    Query(query::Args),
    /// Index a drive or folder once and show how long it takes
    Scan(scan::Args),
    /// Measure search speed on made-up files
    Bench(bench::Args),
    /// Check that everything WinFinite needs is working
    Doctor,
    /// Manage the index service (needs administrator rights)
    #[command(subcommand)]
    Service(service::Command),
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Query(args) => query::run(&args),
        Command::Scan(args) => scan::run(&args),
        Command::Bench(args) => bench::run(&args),
        Command::Doctor => doctor::run(),
        Command::Service(command) => service::run(command),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("winfinite: {error:#}");
            ExitCode::FAILURE
        }
    }
}
