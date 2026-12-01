mod agents;
mod args;
mod device;
mod modes;
mod render;
mod run;
mod service;
mod session;
mod workspace;

use clap::Parser;

const BUILD: protocol::Build = protocol::this_build!();

fn main() {
    if let Err(e) = run::run(args::Args::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}
