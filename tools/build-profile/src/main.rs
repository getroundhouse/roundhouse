//! Measures a clean Linux test build and compares it with the scheduled builds of main.

#![warn(clippy::wildcard_enum_match_arm)]

mod build;
mod history;
mod log;
mod memory;
mod report;

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
enum Command {
    /// Sample the build's Linux cgroup until Cargo closes its standard output.
    Measure { output: PathBuf, group: PathBuf, metadata: PathBuf },
    /// Write the Actions summary and, on scheduled runs, the next baseline.
    Report { output: PathBuf, previous: Option<PathBuf> },
}

fn main() -> anyhow::Result<()> {
    match Command::parse() {
        Command::Measure { output, group, metadata } => build::measure(&output, &group, &metadata),
        Command::Report { output, previous } => report::publish(&output, previous.as_deref()),
    }
}
