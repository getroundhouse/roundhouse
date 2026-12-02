mod agents;
mod args;
mod device;
mod modes;
mod render;
mod run;
mod service;
mod session;
mod whose_hub;
mod workspace;

use clap::Parser;

const BUILD: protocol::Build = protocol::this_build!();

/// What comes before an error this program prints, which a command that runs this program again takes off the error
/// it passes on.
const ERROR_PREFIX: &str = "error: ";

fn main() {
    if let Err(e) = run::run(args::Args::parse()) {
        eprintln!("{ERROR_PREFIX}{e:#}");
        std::process::exit(1);
    }
}
