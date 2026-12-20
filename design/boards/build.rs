//! Makes every board a module of the program: each Rust file in a folder here, such as `components/chip-kinds.rs`.

use std::env;
use std::path::PathBuf;

use anyhow::Context as _;

fn main() -> anyhow::Result<()> {
    // Read as the script runs, not as it's built, so a build directory copied from another checkout finds this
    // one's boards rather than that one's.
    let boards = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let out = PathBuf::from(env::var("OUT_DIR")?).join("boards.rs");
    // The folder and everything in it, so a board that's added or taken away is found.
    println!("cargo::rerun-if-changed={}", boards.display());
    let written = board_files::modules(&board_files::found(&boards)?);
    std::fs::write(&out, written).with_context(|| format!("writing {}", out.display()))
}
