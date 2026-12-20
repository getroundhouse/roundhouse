//! What a ready board frames is held to an approved picture of it. Named as the gallery's tests are, since a picture is
//! exact to the Mac that approved it, as theirs are.

use board::Gallery;
use board::outline::Checked;

/// Each is cut from where it is on its board, so it's as wide as the board makes it, and named by its board, what
/// it's drawn for and its ID, such as `components/chip-kinds/desk.pointer.wide/file.regular.desk.chip`. The comparison
/// leaves out whole windows, which the app galleries don't hold to approved images.
#[test]
fn every_component_a_ready_board_frames_matches_its_approved_picture() {
    let mut gallery = Gallery::default();
    for listed in super::found::BOARDS {
        gallery.check(listed.name, Checked::new(listed.made).unwrap()).unwrap();
    }
    spec_screens::report(&gallery.problems());
}
