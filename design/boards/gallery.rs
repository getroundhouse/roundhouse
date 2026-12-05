//! A board draws what the app draws: the gallery's sheet of chips, written as a board, is its approved picture. Named
//! as the gallery's tests are, since the picture is exact to the Mac that approved it, as theirs are.

use std::path::Path;

use board::Id;
use board::outline::Checked;
use spec_screens::Verdict;

use super::found::components::chip_kinds::chip_kinds;

#[test]
fn the_chips_sheet_written_as_a_board_matches_the_gallerys_pixel_for_pixel() {
    let approved = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/spec/screens/chip-kinds.png");
    let sheet = Id::new("chip-kinds").unwrap();

    let board = Checked::new(chip_kinds, &board::Screens::in_folder(super::SCREENS)).unwrap();

    let drawn = board::render(&board, Some(&sheet)).unwrap().image;

    let verdict = spec_screens::compare_file(&approved, &drawn);
    assert!(
        matches!(verdict, Verdict::Matches),
        "the board's sheet, {} by {} pixels, isn't the approved {}",
        drawn.width(),
        drawn.height(),
        approved.display()
    );
}
