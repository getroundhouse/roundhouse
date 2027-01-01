//! An image as a chat holds it once it's read: what's drawn in the column, and what a click opens.

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Image, ImageSource, RenderImage, Task, Window};
use image_view::{Drawing, Picture as ViewPicture, PixelSize, Tiled};

#[derive(Clone)]
pub(crate) enum Drawable {
    /// A prompt's or a tool's, which GPUI decodes off the main thread as it's first drawn.
    Undecoded,
    Decoded(Decoded),
}

/// One whose pixels the chat holds, since it decoded them as it read it.
#[derive(Clone)]
pub(crate) enum Decoded {
    Whole(Arc<RenderImage>),
    Drawing(Drawing),
    /// A smaller copy to draw in the column, of one too big to draw as one picture.
    Shrunk(Arc<RenderImage>),
}

/// An image and its size, turned as its orientation says.
#[derive(Clone)]
pub(crate) struct Picture<D = Drawable> {
    pub(crate) image: D,
    pub(crate) size: PixelSize,
    /// As it was read, which one too big for the column is opened from, and any is copied and saved from.
    pub(crate) file: Arc<Image>,
}

impl Picture {
    /// With a smaller copy to draw in the column, if it has too many pixels to draw as one picture, which would draw
    /// nothing. Decoding it takes a while, so it's for a background thread.
    pub(crate) fn shrunk_to_draw(self) -> Picture {
        match self.image {
            Drawable::Undecoded if !image_view::fits_one_picture(self.size) => {
                let image = Decoded::shrunk(&self.file).map_or(Drawable::Undecoded, Drawable::Decoded);
                Picture { image, ..self }
            }
            Drawable::Undecoded | Drawable::Decoded(_) => self,
        }
    }

    pub(crate) fn inline(&self) -> ImageSource {
        match &self.image {
            Drawable::Undecoded => self.file.clone().into(),
            Drawable::Decoded(decoded) => decoded.drawn().clone().into(),
        }
    }

    pub(super) fn open(self, window: &mut Window, cx: &mut App) -> Opening {
        match self.image {
            Drawable::Decoded(Decoded::Drawing(drawing)) => {
                Opening { now: Some(ViewPicture::Drawing(drawing)), cutting: None }
            }
            Drawable::Decoded(Decoded::Whole(drawn)) => Opening::whole(drawn, cx),
            Drawable::Decoded(Decoded::Shrunk(drawn)) => Opening::from_bytes(self.file, Some(drawn), cx),
            Drawable::Undecoded => match self.file.clone().get_render_image(window, cx) {
                Some(drawn) => Opening::whole(drawn, cx),
                None => Opening::from_bytes(self.file, None, cx),
            },
        }
    }
}

/// The column's copy can show while the full bitmap is being cut into tiles.
pub(super) struct Opening {
    pub(super) now: Option<ViewPicture>,
    pub(super) cutting: Option<Task<Option<Tiled>>>,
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
    pub(crate) fn shrunk(image: &Image) -> Option<Decoded> {
        Some(Decoded::Shrunk(image_view::one_picture(&decode(image)?)))
    }

    pub(crate) fn drawn(&self) -> &Arc<RenderImage> {
        match self {
            Decoded::Drawing(drawing) => drawing.preview(),
            Decoded::Whole(drawn) | Decoded::Shrunk(drawn) => drawn,
        }
    }
}

impl From<Picture<Decoded>> for Picture {
    fn from(picture: Picture<Decoded>) -> Self {
        Picture { image: Drawable::Decoded(picture.image), size: picture.size, file: picture.file }
    }
}
