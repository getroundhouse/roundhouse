use gpui_kit::{Pixels, Size};
use look::{EDGE, pixels};

/// An image's size in pixels, the way it's drawn, as a photo's orientation turns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

impl PixelSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    /// Its width over its height.
    pub fn shape(self) -> f32 {
        pixels(self.width) / pixels(self.height)
    }

    pub fn longest_side(self) -> u32 {
        self.width.max(self.height)
    }
}

/// The scale that fits an image in `room`, at most its own size, so images drawn at the same scale keep the sizes they
/// have beside each other.
pub fn fit(image: PixelSize, room: Size<Pixels>) -> f32 {
    let across = (f32::from(room.width) - 2.0 * f32::from(EDGE)) / pixels(image.width.max(1));
    let down = (f32::from(room.height) - 2.0 * f32::from(EDGE)) / pixels(image.height.max(1));
    across.min(down).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    use super::{PixelSize, fit};

    #[test]
    fn an_image_is_fitted_both_ways_and_never_drawn_bigger_than_it_is() {
        let room = size(px(802.0), px(602.0));
        let fit = |width, height, room| fit(PixelSize::new(width, height), room);

        assert!((fit(1600, 900, room) - 0.5).abs() < 1e-6, "by its width");
        assert!((fit(400, 1200, room) - 0.5).abs() < 1e-6, "by its height");
        assert!((fit(200, 100, room) - 1.0).abs() < 1e-6, "at its own size");
        assert!(fit(200, 100, size(px(0.0), px(0.0))).abs() < 1e-6, "with no room");
    }
}
