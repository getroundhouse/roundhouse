//! Selects, runs and reports the tests for each CI platform.

#![warn(clippy::wildcard_enum_match_arm)]

mod macos;
mod report;
mod run;
mod selection;

use std::process::ExitCode;

use clap::Parser;

fn main() -> anyhow::Result<ExitCode> {
    run::CommandLine::parse().execute()
}
