#[cfg(any(test, feature = "testing"))]
use std::sync::Arc;

use gpui_kit::{App, Div, ParentElement as _, Styled as _, SvgRenderer, div, px};
use image::RgbaImage;
use image_view::{Drawing, Ground, Picture, PixelSize, Tiled, decoded, edged, swap_red_and_blue};
use look::pixels;
use protocol::attachment::{Bitmap, ImageKind, MediaType, describe_size};

#[derive(Clone)]
pub(crate) struct FileImage {
    picture: Picture,
    made_from: ImageKind,
    pub(crate) size: PixelSize,
    bytes: u64,
    /// As [`crate::file_view::hash`] makes it, which tells an image read again that hasn't changed before it's
    /// decoded.
    pub(crate) hash: u64,
}

impl FileImage {
    /// Takes a while for a big image, so it's for a background thread. `None` when it isn't a bitmap, since the worker
    /// sends a drawing as its text, which [`Self::drawn`] draws, or it can't be decoded within the memory the image
    /// crate allows.
    pub(crate) fn read(media_type: MediaType, data: &[u8], hash: u64) -> Option<FileImage> {
        let bitmap = media_type.bitmap()?;
        let frame = decoded(decoder_format(bitmap), data)?;
        let size = PixelSize::new(frame.width(), frame.height());
        let picture = Picture::Tiles(Tiled::cut(frame));
        Some(FileImage { picture, made_from: ImageKind::Bitmap(bitmap), size, bytes: length(data), hash })
    }

    /// An SVG, at the size it says it is. Takes a while, since its words are laid out, so it's for a background thread.
    /// `None` when it isn't one, or has no size.
    pub(crate) fn drawn(svg: &[u8], hash: u64, renderer: SvgRenderer) -> Option<FileImage> {
        let drawing = Drawing::parse(svg, Ground::Transparent, renderer)?;
        let size = drawing.size();
        Some(FileImage {
            picture: Picture::Drawing(drawing),
            made_from: ImageKind::Svg,
            size,
            bytes: length(svg),
            hash,
        })
    }

    /// Red first, as an image is read, and a drawing drawn at the size it says. Copying a big one takes a
    /// while, so it's for a background thread.
    pub(crate) fn pixels(&self) -> Option<RgbaImage> {
        let mut pixels = self.picture.pixels()?;
        swap_red_and_blue(&mut pixels);
        Some(pixels)
    }

    /// Every tile of it, at every size it's kept at.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn pictures(&self) -> Vec<Arc<gpui_kit::RenderImage>> {
        self.picture.pictures()
    }

    /// What it's drawn from, for a view that zooms it.
    pub(crate) fn picture(&self) -> Picture {
        self.picture.clone()
    }

    /// The same picture, which releasing one would take from the other.
    pub(crate) fn is(&self, other: &FileImage) -> bool {
        self.picture.is(&other.picture)
    }

    pub(crate) fn release(&self, cx: &mut App) {
        self.picture.release(cx);
    }

    /// As `PNG · 1440 × 900 · 214 KB`.
    pub(crate) fn describe(&self) -> String {
        format!("{} · {}", self.kind(), self.sizes())
    }

    /// As `1440 × 900 · 214 KB`.
    pub(crate) fn sizes(&self) -> String {
        format!("{} × {} · {}", self.size.width, self.size.height, describe_size(self.bytes))
    }

    pub(crate) fn same_kind(&self, other: &FileImage) -> bool {
        self.kind() == other.kind()
    }

    fn kind(&self) -> &'static str {
        match self.made_from {
            ImageKind::Bitmap(Bitmap::Png) => "PNG",
            ImageKind::Bitmap(Bitmap::Jpeg) => "JPEG",
            ImageKind::Bitmap(Bitmap::Gif) => "GIF",
            ImageKind::Bitmap(Bitmap::Webp) => "WebP",
            ImageKind::Svg => "SVG",
        }
    }

    pub(crate) fn whole(&self, scale: f32, cx: &App) -> Div {
        edged(self.picture.clone().framed(self.size, scale, cx), cx)
    }

    /// `covers` is such as what two images cover between them, so each pixel of it is where the same pixel of the other
    /// is.
    pub(crate) fn within(&self, covers: PixelSize, scale: f32, cx: &App) -> Div {
        let edged = |side: u32| px(pixels(side) * scale + 2.0 * f32::from(look::EDGE));
        div().flex_none().w(edged(covers.width)).h(edged(covers.height)).child(self.whole(scale, cx))
    }
}

fn decoder_format(bitmap: Bitmap) -> image::ImageFormat {
    match bitmap {
        Bitmap::Png => image::ImageFormat::Png,
        Bitmap::Jpeg => image::ImageFormat::Jpeg,
        Bitmap::Gif => image::ImageFormat::Gif,
        Bitmap::Webp => image::ImageFormat::WebP,
    }
}

fn length(data: &[u8]) -> u64 {
    u64::try_from(data.len()).unwrap_or(u64::MAX)
}
