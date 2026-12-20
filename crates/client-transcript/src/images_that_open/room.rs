use gpui_kit::component::{TITLE_BAR_HEIGHT, window_paddings};
use gpui_kit::{Pixels, Size, Window, px, size};
use image_view::{PixelSize, fit};
use look::pixels;

/// All of the window but its own frame, and the strip along the top that the kit's dialogs leave to the window's
/// buttons and to dragging it.
pub(crate) fn room(window: &Window) -> Size<Pixels> {
    let frame = window_paddings(window);
    let clear = TITLE_BAR_HEIGHT * 2.0;
    let viewport = window.viewport_size();
    size(viewport.width - frame.left - frame.right - clear, viewport.height - frame.top - frame.bottom - clear)
}

pub(crate) fn fitted(image: PixelSize, room: Size<Pixels>) -> Size<Pixels> {
    let scale = fit(image, room);
    size(px(pixels(image.width) * scale), px(pixels(image.height) * scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Room 932 by 732, which leaves 930 by 730 for an image inside its edge.
    fn in_the_room(width: u32, height: u32) -> Size<Pixels> {
        fitted(PixelSize::new(width, height), size(px(932.0), px(732.0)))
    }

    #[test]
    fn an_image_that_fits_is_as_big_as_it_is() {
        assert_eq!(in_the_room(400, 300), size(px(400.0), px(300.0)));
        assert_eq!(in_the_room(930, 730), size(px(930.0), px(730.0)), "to the edge of the room");
    }

    #[test]
    fn one_too_big_shrinks_to_fit_at_its_own_shape() {
        assert_eq!(in_the_room(9300, 100), size(px(930.0), px(10.0)), "too wide");
        assert_eq!(in_the_room(100, 7300), size(px(10.0), px(730.0)), "too tall");
        assert_eq!(in_the_room(1860, 2920), size(px(465.0), px(730.0)), "both, by whichever is further over");
    }
}
