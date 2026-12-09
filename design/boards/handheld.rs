//! The program draws a part at a handheld's sizes by running itself, since a process draws at one reach. Only on a
//! Mac, where a board is drawn.

#![cfg(test)]
#![cfg(target_os = "macos")]

use std::path::Path;
use std::process::Command;

/// How big the program draws the Type board's element `id`, alone, in pixels.
fn drawn(id: &str, folder: &Path) -> (u32, u32) {
    let out = folder.join(format!("{id}.png"));
    let ran = Command::new(env!("CARGO_BIN_EXE_boards"))
        .args(["render", "foundations/type", "--only", id])
        .arg(&out)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    image::image_dimensions(&out).unwrap()
}

#[test]
fn every_kind_of_text_is_drawn_bigger_at_a_handhelds_sizes_than_at_a_desks_on_one_board() {
    let folder = tempfile::tempdir().unwrap();

    let (desk, handheld) = (drawn("kinds", folder.path()), drawn("handheld-kinds", folder.path()));

    assert!(handheld.0 > desk.0 && handheld.1 > desk.1, "{desk:?} at a desk, {handheld:?} on a handheld");
}
