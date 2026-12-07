//! `boards render components/chip-kinds OUT.png` draws one of the repo's boards, `check` says what's wrong with one,
//! and `inspect` prints where each of its elements is. A board is a Rust file in a folder here named for its area of
//! the spec, which the build makes a module, so every board is compiled with the workspace.

#[expect(clippy::too_many_lines, reason = "a board's function is one expression, with a line for each of its parts")]
pub mod found {
    include!(concat!(env!("OUT_DIR"), "/boards.rs"));
}

#[cfg(test)]
mod tests;

#[cfg(all(test, target_os = "macos"))]
mod gallery;

/// The folder the gallery's approved images are in.
const SCREENS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/spec/screens");

fn main() -> std::process::ExitCode {
    board::run(found::BOARDS, &board::Screens::in_folder(SCREENS), std::env::args_os())
}
