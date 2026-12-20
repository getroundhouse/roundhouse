//! It takes none of the Windows API's types, so its tests run on every platform.

/// What was done with the icon, from the message's `LPARAM`: its low 16 bits, as Win32's `LOWORD` reads them.
#[expect(clippy::cast_possible_truncation, reason = "it keeps the low 16 bits, as Win32's LOWORD does")]
pub(super) fn what(lparam: isize) -> u32 {
    u32::from(lparam.cast_unsigned() as u16)
}

/// Where on the screen the icon was used, from the message's `WPARAM`, as Windows' later versions say it: each half is
/// 16 signed bits, so a point on a display left of or above the main one is negative.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "each half is 16 bits, signed, as Win32's GET_X_LPARAM and GET_Y_LPARAM read them"
)]
pub(super) fn at(wparam: usize) -> (i32, i32) {
    (i32::from(wparam as u16 as i16), i32::from((wparam >> 16) as u16 as i16))
}

#[cfg(test)]
mod tests {
    /// A right click is told as `WM_CONTEXTMENU`, with the icon's number in the high half.
    #[test]
    fn what_was_done_is_the_low_half_alone() {
        assert_eq!(super::what(0x0001_007b), 0x7b);
        assert_eq!(super::what(0x0400), 0x400);
    }

    #[test]
    fn a_point_left_of_or_above_the_main_display_is_negative() {
        assert_eq!(super::at((0x0409 << 16) | 0x003c), (60, 1033));
        let left_and_above = (0xffff_usize << 16) | 0xff38;
        assert_eq!(super::at(left_and_above), (-200, -1));
    }
}
