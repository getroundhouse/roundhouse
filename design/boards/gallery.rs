//! What a ready board frames is held to an approved picture of it. Named as the gallery's tests are, since a picture is
//! exact to the Mac that approved it, as theirs are.

use board::outline::Checked;
use board::prelude::Status;
use spec_screens::{BOARDS, Picture};

/// Each is cut from where it is on its board, so it's as wide as the board makes it, and named by its board, what
/// it's drawn for and its ID, such as `components/chip-kinds/desk.pointer.wide/file.regular.desk.chip`. The comparison
/// leaves out whole windows, which the app galleries don't hold to approved images.
#[test]
fn every_component_a_ready_board_frames_matches_its_approved_picture() {
    let mut problems = Vec::new();
    let mut named = Vec::new();

    for listed in super::found::BOARDS {
        let board = Checked::new(listed.made).unwrap().without_windows();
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
