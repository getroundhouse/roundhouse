//! The gallery draws only on the Mac that approved its images, so where the spec has each screen is checked here, where
//! every run of the tests on a Mac checks it.

use spec_screens::PHONE;

#[test]
fn every_screen_the_gallery_draws_has_its_place_in_the_spec() {
    let screens = crate::gallery::every_screen();

    let misplaced: Vec<String> = screens.filter_map(|(name, spec)| PHONE.misplaced(name, spec)).collect();

    assert!(misplaced.is_empty(), "{}", misplaced.join("\n"));
}
