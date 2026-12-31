mod args;
mod device;
mod hubs_build;
mod introducing;
mod run;
mod service;
mod updates;
mod whose_hub;

use clap::Parser;

release_guard::forbid_testing_in_release!();

const BUILD: protocol::Build = protocol::this_build!();

/// What comes before an error this program prints, which a command that runs this program again takes off the error
/// it passes on.
const ERROR_PREFIX: &str = "error: ";

fn main() {
    if let Err(e) = run::run(args::Args::try_parse()) {
        eprintln!("{ERROR_PREFIX}{e:#}");
        std::process::exit(1);
    }
}
