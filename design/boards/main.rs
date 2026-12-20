//! `boards render components/chip-kinds OUT.png` draws one of the repo's boards, `check` says what's wrong with one,
//! and `outline`, `look`, `overview` and `compare` are how an agent reads one a part at a time, as
//! `docs/reference/boards.md` says. A board is a Rust file in a folder here named for its area of the spec, which the
//! build makes a module, so every board is compiled with the workspace.

#[expect(clippy::too_many_lines, reason = "a board's function is one expression, with a line for each of its parts")]
pub mod found {
    include!(concat!(env!("OUT_DIR"), "/boards.rs"));
}

#[cfg(test)]
mod tests;

#[cfg(all(test, target_os = "macos"))]
mod gallery;

fn main() -> std::process::ExitCode {
    board::run(found::BOARDS, std::env::args_os())
}
