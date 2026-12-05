use super::{Counted, Found};

#[test]
fn the_bar_says_whether_there_may_be_more() {
    let said = |shown, total, counted| Found { shown, total, counted }.said();

    assert_eq!(said(Some(0), 3, Counted::All), "1 of 3");
    assert_eq!(said(Some(0), 3, Counted::Counting), "1 of 3…");
    assert_eq!(said(Some(0), 3, Counted::Loaded), "1 of 3+");
    assert_eq!(said(None, 2, Counted::Loaded), "2 found+");
    assert_eq!(said(Some(999), 1_212, Counted::All), "1,000 of 1,212", "each count whole");
    assert_eq!(said(None, 1_212, Counted::Counting), "1,212 found…");
    assert_eq!(said(None, 0, Counted::All), "No matches");
    assert_eq!(said(None, 0, Counted::Counting), "Finding…");
    assert_eq!(said(None, 0, Counted::Loaded), "No matches loaded");
}
