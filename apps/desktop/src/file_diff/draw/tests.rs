use super::super::layout::Fold;
use super::{BETWEEN_ARROWS, arrows, gutter, unchanged};

/// A fold in the middle of a file has an arrow up and an arrow down, side by side in the gutter.
#[test]
fn a_folds_two_arrows_fit_the_gutter_in_either_view_whatever_the_lines_go_up_to() {
    let arrows = look::ControlSize::Small.height() * 2. + BETWEEN_ARROWS.size();
    for highest in [1, 9, 999, 1_000, 100_000, usize::MAX] {
        for split in [false, true] {
            let (_, gutter) = gutter(highest, split);

            assert!(gutter >= arrows, "{highest} lines, split {split}: {gutter:?} for arrows {arrows:?}");
        }
    }
}

#[spec_link::spec(
    "diff/file-tab.md",
    "a-file-s-changes-show-with-three-lines-either-side-and-the-lines-between-fold-into-a-row-that-says-how-many-there-are"
)]
#[test]
fn a_folds_row_says_how_many_lines_it_holds() {
    assert_eq!(unchanged(1), "1 unchanged line");
    assert_eq!(unchanged(26), "26 unchanged lines");
    assert_eq!(unchanged(1_204), "1,204 unchanged lines", "with a comma, as other counts are");
}

/// The kit draws a button's tooltip as plain text, which a test of the window can't read, so this reads what each arrow
/// is given to say.
#[spec_link::spec(
    "diff/file-tab.md",
    "a-file-s-changes-show-with-three-lines-either-side-and-the-lines-between-fold-into-a-row-that-says-how-many-there-are"
)]
#[test]
fn each_of_a_folds_arrows_says_what_it_shows() {
    let fold = |old: std::ops::Range<u32>, top, end, opens| Fold { new_start: old.start, old, top, end, opens };
    let said = |fold: &Fold| arrows(fold).into_iter().map(|(_, _, says, opens)| (says, opens)).collect::<Vec<_>>();

    let between = fold(10..40, false, false, true);
    let both = [("Show 20 lines below".into(), 10..30), ("Show 20 lines above".into(), 20..40)];
    assert_eq!(said(&between), both, "20 at a time either way");
    let at_the_top = fold(0..7, true, false, true);
    assert_eq!(said(&at_the_top), [("Show 7 lines above".into(), 0..7)], "only up from the change below");
    let short = fold(13..26, false, false, true);
    assert_eq!(said(&short), [("Show the 13 lines".into(), 13..26)], "all at once");
    let everything = fold(0..1_204, true, true, true);
    assert_eq!(said(&everything), [("Show the 1,204 lines".into(), 0..1_204)], "with nothing changed either side");
    assert_eq!(said(&fold(10..40, false, false, false)), [], "a fold that can't open has no arrows");
}
