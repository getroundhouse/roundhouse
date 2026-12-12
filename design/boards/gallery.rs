//! A board draws what the app draws: the gallery's sheet of chips, written as a board, is its approved picture, and
//! what a ready board frames is held to an approved picture of it. Named as the gallery's tests are, since a picture is
//! exact to the Mac that approved it, as theirs are.

use std::path::Path;

use board::Id;
use board::outline::Checked;
use board::prelude::Status;
use spec_screens::{BOARDS, Picture, Verdict};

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

/// Each is cut from where it is on its board, so it's as wide as the board makes it, and named by its board, what
/// it's drawn for and its ID, such as `components/chip-kinds/desk.pointer.wide/file`. The board is drawn without the
/// windows and the screens from a build that the gallery draws only when it's asked, so it's drawn the same in every
/// checkout.
#[test]
fn every_component_a_ready_board_frames_matches_its_approved_picture() {
    let screens = board::Screens::in_folder(super::SCREENS);
    let mut problems = Vec::new();
    let mut named = Vec::new();

    for listed in super::found::BOARDS {
        let board = Checked::new(listed.made, &screens).unwrap().with_approved_screens_only();
        if board.status() != Status::Ready {
            continue;
        }
        for framed in board::frames(&board).unwrap() {
            let name = format!("{}/{}/{}", listed.name, framed.drawn_at.called(), framed.id);
            problems.extend(BOARDS.look_at(&name, &Picture { image: framed.image, settled: true }));
            named.push(name);
        }
    }

    let unheld = BOARDS.without_a_name(&named);
    problems.extend(unheld.into_iter().map(|name| format!("{name}.png is no ready board's frame")));
    spec_screens::report(&problems);
}
