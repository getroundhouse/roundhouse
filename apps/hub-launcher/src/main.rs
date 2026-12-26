//! Runs the program its arguments name and waits for it, for launchd on a Mac.
//!
//! A Mac's release ships `tools/package/hub-launcher`, built from this once, and never a new build. macOS blocks the
//! local network for every running worker when the launcher's build changes, as `docs/reference/macos-permissions.md`
//! says. So nothing about a release, a hub or an installation belongs here.

use std::process::ExitCode;

release_guard::forbid_testing_in_release!();

#[cfg(unix)]
mod launching;

#[cfg(unix)]
fn main() -> ExitCode {
    let home = std::env::var_os("HOME");
    launching::run(std::env::args_os().skip(1), home.as_deref()).unwrap_or_else(|error| {
        eprintln!("{error}");
        ExitCode::FAILURE
    })
}

#[cfg(windows)]
fn main() -> ExitCode {
    ExitCode::FAILURE
}
