//! GPUI rounds each edge of what it paints to a whole pixel by itself, so small shapes that fall between pixels come
//! out different sizes, and one inside another sits off its middle.

use gpui_kit::{Pixels, px};

pub(crate) fn odd(pixels: f32) -> bool {
    (pixels / 2.0).rem_euclid(1.0) > 0.25
}

/// On a pixel's middle if it's an odd number of pixels across, and on the line between two if even.
pub(crate) fn on_whole_pixels(at: f32, across: f32) -> f32 {
    if odd(across) { at.floor() + 0.5 } else { at.round() }
}

/// At least 1, or 2. What's centred on something else is as odd or as even as it is, so both have the same middle.
pub(crate) fn of_parity(pixels: f32, odd: bool) -> f32 {
    if odd { (((pixels - 1.0) / 2.0).round() * 2.0 + 1.0).max(1.0) } else { ((pixels / 2.0).round() * 2.0).max(2.0) }
}

pub(crate) fn in_pixels(length: Pixels, scale: f32) -> f32 {
    (length / px(1.0) * scale).round()
}

pub(crate) fn in_points(pixels: f32, scale: f32) -> Pixels {
    px(pixels / scale)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a length across a mark, rounded first, and far inside an i16's range"
)]
pub(crate) fn whole(pixels: f32) -> i16 {
    pixels.round() as i16
}

#[cfg(test)]
mod tests {
    use super::{odd, of_parity, on_whole_pixels};

    #[test]
    fn what_is_odd_across_centres_on_a_pixel_and_what_is_even_between_two() {
        for (at, across, on) in
            [(12.5, 5.0, 12.5), (12.5, 4.0, 13.0), (12.2, 3.0, 12.5), (12.2, 2.0, 12.0), (0.4, 1.0, 0.5)]
        {
            assert!((on_whole_pixels(at, across) - on).abs() < f32::EPSILON, "{across} across near {at}");
            let edge = on - across / 2.0;
            assert!(edge.fract().abs() < f32::EPSILON, "{across} across at {on} starts at {edge}");
        }
    }

    #[test]
    fn the_nearest_width_of_a_parity_is_whole_and_of_that_parity() {
        for tenths in 0_u8..200 {
            let pixels = f32::from(tenths) / 10.0;
            for is_odd in [true, false] {
                let width = of_parity(pixels, is_odd);

                assert_eq!(odd(width), is_odd, "{pixels} as {width}");
                assert!(width.fract().abs() < f32::EPSILON && width >= 1.0, "{pixels} as {width}");
                assert!((width - pixels).abs() <= 1.0 || pixels < 2.0, "{pixels} as {width}");
            }
        }
    }
}
