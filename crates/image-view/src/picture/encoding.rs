//! Other apps paste fewer kinds of image than Roundhouse draws, and each of them takes a PNG.

use std::io::Cursor;

use gpui_kit::{Hsla, Image, ImageFormat, SvgRenderer};
use image::{DynamicImage, Rgba, RgbaImage, imageops};

use super::decoding::decoded;
use super::svg::{Drawing, Ground};

/// The image as a PNG, over `ground` if it's given one, such as a diagram whose light text would be lost on a white
/// page. An animation gives its first frame. `None` if it can't be read. Takes a while, so it's for a background
/// thread.
pub fn png(image: &Image, ground: Option<Hsla>, renderer: SvgRenderer) -> Option<Vec<u8>> {
    let bytes = image.bytes();
    let pixels = match image.format() {
        ImageFormat::Png if ground.is_none() => return Some(bytes.to_vec()),
        ImageFormat::Svg => Drawing::parse(bytes, Ground::Transparent, renderer)?.pixels()?.into(),
        ImageFormat::Png
        | ImageFormat::Jpeg
        | ImageFormat::Webp
        | ImageFormat::Gif
        | ImageFormat::Bmp
        | ImageFormat::Tiff
        | ImageFormat::Ico
        | ImageFormat::Pnm => decoded(image::guess_format(bytes).ok()?, bytes)?,
    };
    let mut png = Cursor::new(Vec::new());
    over(ground, pixels).write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

fn over(ground: Option<Hsla>, pixels: DynamicImage) -> DynamicImage {
    let Some(ground) = ground else { return pixels };
    let color = Rgba(u32::from(gpui_kit::Rgba::from(ground)).to_be_bytes());
    let mut whole = RgbaImage::from_pixel(pixels.width(), pixels.height(), color);
    imageops::overlay(&mut whole, &pixels.into_rgba8(), 0, 0);
    whole.into()
}
