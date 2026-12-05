//! What every board in the repo is held to wherever the workspace is tested, since a board is drawn only on a Mac.

use std::path::{Path, PathBuf};
use std::process::Command;

use board::outline::Checked;
use board::outline::source::check;

use super::SCREENS;
use super::found::BOARDS;

/// Each refusal as `file:line:column: what's wrong`, as the program says it.
fn said(refused: &[(&board::Listed, Vec<board::Refusal>)]) -> String {
    let lines = refused.iter().flat_map(|(listed, refusals)| {
        let file = listed.file();
        refusals.iter().map(move |refusal| refusal.in_file(&file).to_string())
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn every_boards_file_is_the_boards_parts_and_nothing_that_makes_it_code() {
    assert!(!BOARDS.is_empty(), "the build found no boards");

    let refused: Vec<_> = BOARDS.iter().filter_map(|listed| Some((listed, check(listed.source).err()?))).collect();

    assert!(refused.is_empty(), "\n{}", said(&refused));
}

#[test]
fn every_board_passes_its_check() {
    let screens = board::Screens::in_folder(SCREENS);

    let refused: Vec<_> =
        BOARDS.iter().filter_map(|listed| Some((listed, Checked::new(listed.made, &screens).err()?))).collect();

    assert!(refused.is_empty(), "\n{}", said(&refused));
}

/// The settings a board's file is formatted with, from the repository's root, which give their own reasons.
const FORMAT: &str = "design/boards/format.toml";

/// `cargo fmt` doesn't reach a board's file, since the build takes each in whole rather than as a module it's told of,
/// so `rustfmt` is run on them here.
#[test]
fn every_boards_file_is_formatted_as_rustfmt_formats_a_board() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files: Vec<PathBuf> = BOARDS.iter().map(|listed| root.join(listed.file())).collect();

    let checked = Command::new("rustfmt")
        .args(["--check", "--config-path"])
        .arg(root.join(FORMAT))
        .args(&files)
        .output()
        .unwrap();

    assert!(
        checked.status.success(),
        "from the repository's root, run `rustfmt --config-path {FORMAT} FILE` on each of these:\n{}{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
}
