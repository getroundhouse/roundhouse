//! An image as a chat holds it once it's read: what's drawn in the column, and what a click opens.

use std::sync::Arc;

use gpui_kit::{App, Image, ImageSource, RenderImage, Window};
use image_view::{PixelSize, Tiled};

#[derive(Clone)]
pub(crate) enum Drawable {
    /// A prompt's or a tool's, which GPUI decodes off the main thread as it's first drawn.
    Undecoded(Arc<Image>),
    Decoded(Decoded),
}

/// One whose pixels the chat holds, since it decoded them as it read it.
#[derive(Clone)]
pub(crate) enum Decoded {
    Whole(Arc<RenderImage>),
    /// Too big to draw as one picture: a smaller copy to draw in the column, and the image as it was read, to open.
    Shrunk {
        drawn: Arc<RenderImage>,
        whole: Arc<Image>,
    },
}

/// An image and its size, turned as its orientation says.
#[derive(Clone)]
pub(crate) struct Picture<D = Drawable> {
    pub(crate) image: D,
    pub(crate) size: PixelSize,
}

impl Picture {
    /// With a smaller copy to draw in the column, if it has too many pixels to draw as one picture, which would draw
    /// nothing. Decoding it takes a while, so it's for a background thread.
    pub(crate) fn shrunk_to_draw(self) -> Picture {
        match self.image {
            Drawable::Undecoded(image) if !image_view::fits_one_picture(self.size) => {
                let image = Decoded::shrunk(&image).map_or(Drawable::Undecoded(image), Drawable::Decoded);
                Picture { image, ..self }
            }
            Drawable::Undecoded(_) | Drawable::Decoded(_) => self,
        }
    }
}

impl Drawable {
    pub(crate) fn inline(&self) -> ImageSource {
        match self {
            Drawable::Undecoded(image) => image.clone().into(),
            Drawable::Decoded(decoded) => decoded.drawn().clone().into(),
        }
    }

    /// As decoded as it is in the window now, which may have decoded one the chat left to it.
    pub(super) fn decoded_in_window(self, window: &mut Window, cx: &mut App) -> Drawable {
        match self {
            Drawable::Undecoded(image) => match image.clone().get_render_image(window, cx) {
                Some(drawn) => Drawable::Decoded(Decoded::Whole(drawn)),
                None => Drawable::Undecoded(image),
            },
            decoded @ Drawable::Decoded(_) => decoded,
        }
    }

    /// What's drawn now, if it's decoded.
    pub(super) fn drawn(&self) -> Option<Arc<RenderImage>> {
        match self {
            Drawable::Undecoded(_) => None,
            Drawable::Decoded(decoded) => Some(decoded.drawn().clone()),
        }
    }

    /// The whole image cut into tiles, from its pixels where they're decoded whole, or else from its bytes. `None` if
    /// it can't be decoded, or it plays, since its tiles would hold only its first frame. It takes a while for a big
    /// one, so it's for a background thread.
    pub(super) fn cut(&self) -> Option<Tiled> {
        let read = match self {
            Drawable::Decoded(Decoded::Whole(drawn)) => {
                return (drawn.frame_count() == 1).then(|| Tiled::cut_drawn(drawn)).flatten();
            }
            Drawable::Undecoded(read) | Drawable::Decoded(Decoded::Shrunk { whole: read, .. }) => read,
        };
        let format = image::guess_format(read.bytes()).ok()?;
        image_view::decoded(format, read.bytes()).map(Tiled::cut)
    }
}

impl Decoded {
    /// `None` if it can't be decoded. It takes a while, so it's for a background thread.
    pub(crate) fn shrunk(image: &Arc<Image>) -> Option<Decoded> {
        let whole = image_view::decoded(image::guess_format(image.bytes()).ok()?, image.bytes())?;
        Some(Decoded::Shrunk { drawn: image_view::one_picture(&whole), whole: image.clone() })
    }

    pub(crate) fn drawn(&self) -> &Arc<RenderImage> {
        match self {
            Decoded::Whole(drawn) | Decoded::Shrunk { drawn, .. } => drawn,
        }
    }
}

impl From<Picture<Decoded>> for Picture {
    fn from(picture: Picture<Decoded>) -> Self {
        Picture { image: Drawable::Decoded(picture.image), size: picture.size }
    }
}
