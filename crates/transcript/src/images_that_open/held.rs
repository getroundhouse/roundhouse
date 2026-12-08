//! An image as a chat holds it once it's read: what's drawn in the column, and what a click opens.

use std::sync::Arc;

use gpui_kit::{Image, ImageSource, RenderImage};
use image_view::PixelSize;

#[derive(Clone)]
pub(crate) enum Held {
    /// A prompt's or a tool's, which GPUI decodes off the main thread as it's first drawn.
    Carried(Arc<Image>),
    Decoded(Decoded),
}

/// One whose pixels the chat holds, since it decoded them as it read it.
#[derive(Clone)]
pub(crate) struct Decoded {
    /// The image, or a smaller copy of one too big to draw as one picture.
    pub(crate) drawn: Arc<RenderImage>,
    /// The image that `drawn` is a smaller copy of, as it was read, to open it from. `None` when `drawn` is all of it.
    pub(super) whole: Option<Arc<Image>>,
}

impl Held {
    /// With a smaller copy to draw in the column, if this many pixels are too many to draw as one picture, which
    /// would draw nothing. Decoding it takes a while, so it's for a background thread.
    pub(crate) fn drawable(self, size: PixelSize) -> Held {
        match self {
            Held::Carried(image) if !image_view::fits_one_picture(size) => match Decoded::shrunk(&image) {
                Some(shrunk) => Held::Decoded(shrunk),
                None => Held::Carried(image),
            },
            held @ (Held::Carried(_) | Held::Decoded(_)) => held,
        }
    }

    pub(crate) fn inline(&self) -> ImageSource {
        match self {
            Held::Carried(image) => image.clone().into(),
            Held::Decoded(decoded) => decoded.drawn.clone().into(),
        }
    }
}

impl Decoded {
    /// `None` if it can't be decoded. It takes a while, so it's for a background thread.
    pub(crate) fn shrunk(image: &Arc<Image>) -> Option<Decoded> {
        let whole = image_view::decoded(image::guess_format(image.bytes()).ok()?, image.bytes())?;
        Some(Decoded { drawn: image_view::one_picture(&whole), whole: Some(image.clone()) })
    }
}

impl From<Arc<RenderImage>> for Decoded {
    fn from(drawn: Arc<RenderImage>) -> Self {
        Decoded { drawn, whole: None }
    }
}

impl From<Decoded> for Held {
    fn from(decoded: Decoded) -> Self {
        Held::Decoded(decoded)
    }
}
