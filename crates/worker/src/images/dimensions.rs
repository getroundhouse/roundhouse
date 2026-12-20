//! A compressed screenshot can be small enough to keep and still take gigabytes to open. Check the dimensions
//! before it goes into history, without rasterizing it or following references in a drawing.

use std::io::Cursor;

use image::{ImageDecoder as _, ImageReader};
use protocol::attachment::MediaType;

// Leave room for a tall board. A four-byte pixel buffer tops out at 256 MiB, including for a very narrow strip.
const MAX_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_SIDE: u32 = 32_768;
const MAX_DECODED_BYTES: u64 = 256 * 1024 * 1024;

pub(super) fn check(kind: MediaType, bytes: &[u8]) -> Result<(), &'static str> {
    let invalid = "isn't a readable image";
    let ((width, height), decoded) = if kind == MediaType::Svg {
        let resolver =
            usvg::ImageHrefResolver { resolve_string: Box::new(|_, _| None), resolve_data: Box::new(|_, _, _| None) };
        let options = usvg::Options { image_href_resolver: resolver, ..Default::default() };
        let text = std::str::from_utf8(bytes).map_err(|_| invalid)?;
        let drawing = usvg::Tree::from_str(text, &options).map_err(|_| invalid)?;
        let size = drawing.size().to_int_size();
        ((size.width(), size.height()), None)
    } else {
        let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| invalid)?;
        let decoder = reader.into_decoder().map_err(|_| invalid)?;
        (decoder.dimensions(), Some(decoder.total_bytes()))
    };
    if width == 0 || height == 0 {
        return Err(invalid);
    }
    if width.max(height) > MAX_SIDE {
        return Err("is more than 32,768 pixels wide or tall");
    }
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err("has more than 67,108,864 pixels");
    }
    if decoded.is_some_and(|bytes| bytes > MAX_DECODED_BYTES) {
        return Err("needs more than 256 MiB to decode");
    }
    Ok(())
}
