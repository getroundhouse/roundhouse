use crate::terminal::{Bounds, CellColor, CellStyle, Underline};

#[test]
fn unknown_terminal_styles_keep_their_fallbacks_and_an_unknown_unit_selects_nothing() {
    // Variant 23 carries a field the reader has never seen.
    assert_eq!(rrpc::decode::<Bounds>(&[0x82, 23, 0xa1, 1, 2]), Ok(Bounds::Unknown));
    let style = [0xa3, 1, 0, 3, 0x82, 23, 0xa1, 1, 2, 5, 0x82, 23, 0xa0];
    let decoded = rrpc::decode::<CellStyle>(&style).unwrap();
    assert_eq!(decoded.foreground, Some(CellColor::Unknown));
    assert_eq!(decoded.underline, Some(Underline::Unknown));
}
