//! GPUI draws an image whole from one texture, which is how an image is drawn where it's small, such as in a column of
//! text. One too big for a texture is drawn there from a smaller copy, and from its tiles where it's opened.

use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder as _, ImageFormat, ImageReader, RgbaImage};

use super::size::PixelSize;
use super::tiled::swap_red_and_blue;

/// The longest side drawn as one picture: half the 16,384 pixels a Mac's GPU holds, since some GPUs hold fewer, and
/// still more than a column shows of an image.
pub(super) const ONE_PICTURE: u32 = 8192;

/// Whether an image of this many pixels is drawn whole as one picture, on any GPU.
pub fn fits_one_picture(size: PixelSize) -> bool {
    size.longest_side() <= ONE_PICTURE
}

/// The image, turned as its orientation says. `None` if it can't be decoded within the memory the image crate allows.
/// Takes a while for a big image, so it's for a background thread.
pub fn decoded(format: ImageFormat, data: &[u8]) -> Option<DynamicImage> {
    let mut decoder = ImageReader::with_format(Cursor::new(data), format).into_decoder().ok()?;
    let orientation = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(image)
}

/// A copy of an image too big to draw as one picture, small enough that it is, for where the image is drawn small.
/// Takes a while, so it's for a background thread.
pub fn one_picture(image: &DynamicImage) -> Arc<RenderImage> {
    thumbnail(image, ONE_PICTURE)
}

/// A single frame small enough for a slot whose longer side is `edge` device pixels.
pub fn thumbnail(image: &DynamicImage, edge: u32) -> Arc<RenderImage> {
    from_rgba(image.thumbnail(edge, edge).into_rgba8())
}

/// Reorders the channels in place for GPUI and keeps the frame at its original size.
pub fn from_rgba(mut pixels: RgbaImage) -> Arc<RenderImage> {
    swap_red_and_blue(&mut pixels);
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}
