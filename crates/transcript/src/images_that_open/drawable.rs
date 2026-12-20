//! An image as a chat holds it once it's read: what's drawn in the column, and what a click opens.

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Image, ImageSource, RenderImage, Task, Window};
use image_view::{Drawing, Picture as ViewPicture, PixelSize, Tiled};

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
    Drawing(Drawing),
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

/// The column's copy can show while the full bitmap is being cut into tiles.
pub(super) struct Opening {
    pub(super) now: Option<ViewPicture>,
    pub(super) cutting: Option<Task<Option<Tiled>>>,
}

impl Drawable {
    pub(crate) fn inline(&self) -> ImageSource {
        match self {
            Drawable::Undecoded(image) => image.clone().into(),
            Drawable::Decoded(decoded) => decoded.drawn().clone().into(),
        }
    }

    pub(super) fn open(self, window: &mut Window, cx: &mut App) -> Opening {
        match self {
            Self::Decoded(Decoded::Drawing(drawing)) => {
                Opening { now: Some(ViewPicture::Drawing(drawing)), cutting: None }
            }
            Self::Decoded(Decoded::Whole(drawn)) => Opening::whole(drawn, cx),
            Self::Decoded(Decoded::Shrunk { drawn, whole }) => Opening::from_bytes(whole, Some(drawn), cx),
            Self::Undecoded(image) => match image.clone().get_render_image(window, cx) {
                Some(drawn) => Opening::whole(drawn, cx),
                None => Opening::from_bytes(image, None, cx),
            },
        }
    }
}

impl Opening {
    fn whole(drawn: Arc<RenderImage>, cx: &App) -> Self {
        // An animation plays whole. Cutting it would leave only its first frame.
        let now = Some(ViewPicture::Tiles(Tiled::whole(drawn.clone())));
        let cutting = (drawn.frame_count() == 1).then(|| cx.background_spawn(async move { Tiled::cut_drawn(&drawn) }));
        Self { now, cutting }
    }

    fn from_bytes(image: Arc<Image>, preview: Option<Arc<RenderImage>>, cx: &App) -> Self {
        let now = preview.map(|drawn| ViewPicture::Tiles(Tiled::whole(drawn)));
        let cutting = cx.background_spawn(async move { decode(&image).map(Tiled::cut) });
        Self { now, cutting: Some(cutting) }
    }
}

fn decode(image: &Image) -> Option<image::DynamicImage> {
    image_view::decoded(image::guess_format(image.bytes()).ok()?, image.bytes())
}

impl Decoded {
    /// `None` if it can't be decoded. It takes a while, so it's for a background thread.
    pub(crate) fn shrunk(image: &Arc<Image>) -> Option<Decoded> {
        let whole = decode(image)?;
        Some(Decoded::Shrunk { drawn: image_view::one_picture(&whole), whole: image.clone() })
    }

    pub(crate) fn drawn(&self) -> &Arc<RenderImage> {
        match self {
            Decoded::Drawing(drawing) => drawing.preview(),
            Decoded::Whole(drawn) | Decoded::Shrunk { drawn, .. } => drawn,
        }
    }
}

impl From<Picture<Decoded>> for Picture {
    fn from(picture: Picture<Decoded>) -> Self {
        Picture { image: Drawable::Decoded(picture.image), size: picture.size }
    }
}
