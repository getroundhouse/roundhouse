//! Prints the nextest filter for the tests CI runs on a Mac: those near code that compiles differently on a Mac, and
//! all desktop UI and agent contract tests.
//!
//! ```sh
//! cargo nextest run --profile mac --workspace -E "$(cargo run --quiet --locked -p mac-tests)"
//! ```

#![warn(clippy::wildcard_enum_match_arm)]

mod cfg;
mod filter;
mod selection;

use anyhow::Context;
use cargo_metadata::MetadataCommand;

fn main() -> anyhow::Result<()> {
    let mut command = MetadataCommand::new();
    if let Some(cargo) = std::env::var_os("CARGO") {
        command.cargo_path(cargo);
    }
    let metadata =
        command.no_deps().other_options(["--locked".to_string()]).exec().context("running cargo metadata")?;
    let targets = selection::targets_from(&metadata.packages);
    let chosen = selection::select(&targets)?;
    println!("{}", filter::format(&chosen));
    Ok(())
}
