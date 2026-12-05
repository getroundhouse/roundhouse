use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::{App, DevicePixels, Div, ParentElement as _, Styled as _, SvgRenderer, SvgSize, div, px, size};
use image::{DynamicImage, ImageDecoder as _, ImageReader, RgbaImage};
use look::pixels;
use protocol::attachment::{MediaType, describe_size};

use image_view::{Tiled, edged, on_checkerboard, swap_red_and_blue};

#[derive(Clone)]
pub(crate) struct FileImage {
    picture: Tiled,
    media_type: MediaType,
    /// The way it's drawn, as a photo's orientation turns it.
    pub(crate) width: u32,
    pub(crate) height: u32,
    bytes: u64,
    /// As [`crate::file_view::hash`] makes it, which tells an image read again that hasn't changed before it's decoded.
    pub(crate) hash: u64,
    /// For an SVG, whose picture is drawn at twice its size so it's sharp on any screen.
    drawing: Option<Drawing>,
}

#[derive(Clone)]
struct Drawing {
    /// As [`transcript::drawings::safe`] writes it.
    svg: Arc<[u8]>,
    renderer: SvgRenderer,
}

impl FileImage {
    /// Takes a while for a big image, so it's for a background thread. `None` when it isn't a kind that's drawn, or it
    /// can't be decoded within the memory the image crate allows.
    pub(crate) fn read(media_type: MediaType, data: &[u8], hash: u64) -> Option<FileImage> {
        let format = match media_type {
            MediaType::Png => image::ImageFormat::Png,
            MediaType::Jpeg => image::ImageFormat::Jpeg,
            MediaType::Gif => image::ImageFormat::Gif,
            MediaType::Webp => image::ImageFormat::WebP,
            // The worker sends a drawing as its text, which `drawn` draws.
            MediaType::Svg
            | MediaType::Text
            | MediaType::Webm
            | MediaType::Mp4
            | MediaType::Mov
            | MediaType::Other
            | MediaType::Unknown => return None,
        };
        let mut decoder = ImageReader::with_format(Cursor::new(data), format).into_decoder().ok()?;
        let orientation = decoder.orientation().ok()?;
        let mut frame = DynamicImage::from_decoder(decoder).ok()?;
        frame.apply_orientation(orientation);
        let (width, height) = (frame.width(), frame.height());
        let picture = Tiled::cut(frame);
        Some(FileImage { picture, media_type, width, height, bytes: length(data), hash, drawing: None })
    }

    /// An SVG, at the size it says it is. Takes a while, since its words are laid out, so it's for a background thread.
    /// `None` when it isn't one, or has no size.
    pub(crate) fn drawn(svg: &[u8], hash: u64, renderer: SvgRenderer) -> Option<FileImage> {
        let safe = transcript::drawings::safe(svg)?;
        let picture = Tiled::whole(renderer.render_single_frame(&safe.svg, 1.).ok()?);
        let (width, height) = safe.size;
        let drawing = Some(Drawing { svg: safe.svg.into(), renderer });
        Some(FileImage { picture, media_type: MediaType::Svg, width, height, bytes: length(svg), hash, drawing })
    }

    /// Red first, as an image is read, and a drawing drawn at the size it says. Copying a big one takes a
    /// while, so it's for a background thread.
    pub(crate) fn pixels(&self) -> Option<RgbaImage> {
        let mut pixels = match &self.drawing {
            Some(drawing) => drawing.at_its_size(self.width, self.height)?,
            None => self.picture.pixels()?,
        };
        swap_red_and_blue(&mut pixels);
        Some(pixels)
    }

    /// Every tile of it, at every size it's kept at.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn pictures(&self) -> Vec<Arc<gpui_kit::RenderImage>> {
        self.picture.pictures()
    }

    /// What it's drawn from, for a view that zooms it.
    pub(crate) fn picture(&self) -> Tiled {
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
        format!("{} × {} · {}", self.width, self.height, describe_size(self.bytes))
    }

    pub(crate) fn same_kind(&self, other: &FileImage) -> bool {
        self.kind() == other.kind()
    }

    fn kind(&self) -> &'static str {
        match self.media_type {
            MediaType::Png => "PNG",
            MediaType::Jpeg => "JPEG",
            MediaType::Gif => "GIF",
            MediaType::Webp => "WebP",
            MediaType::Svg => "SVG",
            MediaType::Text
            | MediaType::Webm
            | MediaType::Mp4
            | MediaType::Mov
            | MediaType::Other
            | MediaType::Unknown => "Image",
        }
    }

    pub(crate) fn whole(&self, scale: f32, cx: &App) -> Div {
        edged(on_checkerboard(self.picture.clone(), (self.width, self.height), scale, cx), cx)
    }

    /// `covers` is such as what two images cover between them, so each pixel of it is where the same pixel of the other
    /// is.
    pub(crate) fn within(&self, covers: (u32, u32), scale: f32, cx: &App) -> Div {
        let (width, height) = covers;
        let edged = |side: u32| px(pixels(side) * scale + 2. * f32::from(look::EDGE));
        div().flex_none().w(edged(width)).h(edged(height)).child(self.whole(scale, cx))
    }
}

impl Drawing {
    /// In GPUI's order of channels, and smaller if it's too big for GPUI to draw.
    fn at_its_size(&self, width: u32, height: u32) -> Option<RgbaImage> {
        let side = |side: u32| i32::try_from(side).ok().map(DevicePixels);
        let exact = SvgSize::ExactSize(size(side(width)?, side(height)?));
        let picture = self.renderer.render_parsed(&self.renderer.parse_svg(&self.svg).ok()?, exact).ok()?;
        let drawn = picture.size(0);
        let side = |side: DevicePixels| u32::try_from(side.0).ok();
        RgbaImage::from_raw(side(drawn.width)?, side(drawn.height)?, picture.as_bytes(0)?.to_vec())
    }
}

fn length(data: &[u8]) -> u64 {
    u64::try_from(data.len()).unwrap_or(u64::MAX)
}
