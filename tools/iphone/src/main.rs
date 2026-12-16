//! The `TestFlight` workflow's job with no keys builds the app and this tool, and the job with the keys runs what that
//! job built, so no dependency compiles beside the keys.

mod args;
mod cargo;
mod changes;
mod connect;
mod git;
mod program;
mod stamp;
mod upload;
mod xcode;

use clap::Parser;

use crate::args::{Cli, Command};
use crate::cargo::Profile;
use crate::xcode::DeviceId;

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let root = git::root()?;
    match cli.command {
        Command::Install { app, device, debug, no_install } => {
            let profile = if debug { Profile::Debug } else { Profile::Release };
            xcode::install(&root, &app.identify()?, &DeviceId::new(device), profile, !no_install)?;
        }
        Command::Compile { out } => cargo::compile_to(&root, &out)?,
        Command::Upload { app, key, binary, notes } => {
            upload::upload(&root, &app.identify()?, &key.read()?, binary.as_deref(), notes.as_deref())?;
        }
        Command::ChangedSince { commit } => println!("{}", changes::changed_since(&root, &commit)?),
        Command::WhatToTest { since } => print!("{}", changes::what_to_test(&root, since.as_deref())?),
    }
    Ok(())
}
