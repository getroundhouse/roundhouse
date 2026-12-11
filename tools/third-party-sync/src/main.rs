//! `third_party/README.md` says when to run each command.

use std::path::Path;
use std::process::ExitCode;

use third_party_sync::{Git, Pin, run};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // This is run from a checkout, by `cargo run -p third-party-sync`, so the checkout it was built in is the one it
    // keeps.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = match root.canonicalize() {
        Ok(root) => root,
        Err(error) => {
            eprintln!("couldn't find the repository at {}: {error}", root.display());
            return ExitCode::FAILURE;
        }
    };
    if run(&Git::new(std::env::vars_os()), &root, &Pin::ours(), &args) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
