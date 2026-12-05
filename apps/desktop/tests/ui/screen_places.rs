//! The gallery draws only on the Mac that approved its images, so where the spec has each screen is checked here, where
//! every run of the tests on a Mac checks it.

use spec_screens::DESKTOP;

#[test]
fn every_screen_the_gallery_captures_has_its_place_in_the_spec() {
    let screens = crate::gallery::screens();

    let misplaced: Vec<String> = screens.filter_map(|screen| DESKTOP.misplaced(screen.name, screen.spec)).collect();

    assert!(misplaced.is_empty(), "{}", misplaced.join("\n"));
}
