//! Each window that draws an image keeps a copy of it on the GPU until it's released.

use std::io::Cursor;
use std::sync::Arc;

use gpui_kit::component::h_flex;
use gpui_kit::{
    AnyElement, App, AvailableSpace, DevicePixels, Div, IntoElement, ObjectFit, ParentElement as _, Pixels,
    RenderImage, Styled, StyledImage as _, SvgRenderer, SvgSize, canvas, checkerboard, div, img, px, size,
};
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader, RgbaImage};
use look::{fit, pixels};
use protocol::attachment::{MediaType, describe_size};

const SQUARE: f32 = 8.;

#[derive(Clone)]
pub(crate) struct FileImage {
    /// In GPUI's order of channels.
    picture: Arc<RenderImage>,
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
        let mut pixels = frame.into_rgba8();
        let (width, height) = pixels.dimensions();
        swap_red_and_blue(&mut pixels);
        let picture = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
        Some(FileImage { picture, media_type, width, height, bytes: length(data), hash, drawing: None })
    }

    /// An SVG, at the size it says it is. Takes a while, since its words are laid out, so it's for a background thread.
    /// `None` when it isn't one, or has no size.
    pub(crate) fn drawn(svg: &[u8], hash: u64, renderer: SvgRenderer) -> Option<FileImage> {
        let safe = transcript::drawings::safe(svg)?;
        let picture = renderer.render_single_frame(&safe.svg, 1.).ok()?;
        let (width, height) = safe.size;
        let drawing = Some(Drawing { svg: safe.svg.into(), renderer });
        Some(FileImage { picture, media_type: MediaType::Svg, width, height, bytes: length(svg), hash, drawing })
    }

    /// Red first, as an image is read, and a drawing drawn at the size it says. Copying a big one takes a
    /// while, so it's for a background thread.
    pub(crate) fn pixels(&self) -> Option<RgbaImage> {
        let mut pixels = match &self.drawing {
            Some(drawing) => drawing.at_its_size(self.width, self.height)?,
            None => RgbaImage::from_raw(self.width, self.height, self.picture.as_bytes(0)?.to_vec())?,
        };
        swap_red_and_blue(&mut pixels);
        Some(pixels)
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn picture(&self) -> Arc<RenderImage> {
        self.picture.clone()
    }

    /// The same picture, which releasing one would take from the other.
    pub(crate) fn is(&self, other: &FileImage) -> bool {
        Arc::ptr_eq(&self.picture, &other.picture)
    }

    pub(crate) fn release(&self, cx: &mut App) {
        release(self.picture.clone(), cx);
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

/// Lets GPUI drop `picture` once the window being updated, which GPUI leaves out, is back among the rest.
pub(crate) fn release(picture: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |cx| cx.drop_image(picture, None));
}

/// GPUI draws what it's given as blue, green, red and alpha, and an image is read as red, green, blue and alpha.
fn swap_red_and_blue(pixels: &mut RgbaImage) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}

pub(crate) fn on_checkerboard(picture: Arc<RenderImage>, covers: (u32, u32), scale: f32, cx: &App) -> Div {
    let drawn = img(picture).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Fill);
    frame(covers, scale).relative().child(checkered(cx)).child(drawn)
}

fn frame((width, height): (u32, u32), scale: f32) -> Div {
    div().w(px(pixels(width) * scale)).h(px(pixels(height) * scale))
}

fn checkered(cx: &App) -> Div {
    let colors = look::colors(cx);
    div().size_full().bg(colors.inset).child(div().size_full().bg(checkerboard(colors.edge, SQUARE)))
}

/// Puts an edge around `drawn`, so an image shows where it ends even when its own colour at its sides is the pane's.
pub(crate) fn edged(drawn: Div, cx: &App) -> Div {
    div().flex_none().border(look::EDGE).border_color(look::colors(cx).edge).child(drawn)
}

/// Down: across, it's always in the middle.
#[derive(Clone, Copy)]
pub(crate) enum Placed {
    Top,
    Middle,
}

/// Never bigger than `covers`. Fitting takes the room's size, which layout alone can't give, so it's laid out once
/// that's known, and the element itself takes no room.
pub(crate) fn fitted(
    covers: (u32, u32),
    placed: Placed,
    draw: impl FnOnce(f32, &App) -> Div + 'static,
) -> impl IntoElement + Styled {
    fitted_over(covers, px(0.), placed, draw)
}

/// Less `below` at its foot for what's drawn under them at its own size, such as a video's bar.
pub(crate) fn fitted_over(
    covers: (u32, u32),
    below: Pixels,
    placed: Placed,
    draw: impl FnOnce(f32, &App) -> Div + 'static,
) -> impl IntoElement + Styled {
    canvas(
        move |bounds, window, cx| {
            let row = h_flex().size_full().justify_center();
            let row = match placed {
                Placed::Top => row.items_start(),
                Placed::Middle => row.items_center(),
            };
            let room = size(bounds.size.width, (bounds.size.height - below).max(px(0.)));
            let mut element: AnyElement = row.child(draw(fit(covers, room), cx)).into_any_element();
            element.prepaint_as_root(bounds.origin, bounds.size.map(AvailableSpace::Definite), window, cx);
            element
        },
        |_, mut element, window, cx| element.paint(window, cx),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::SvgRenderer;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Rgba, RgbaImage};
    use protocol::attachment::MediaType;

    use super::FileImage;

    /// So a window showing one is idle, and draws nothing.
    #[spec_link::spec(
        "files/images-and-videos.md",
        "an-image-shows-as-itself-as-big-as-it-is-or-smaller-to-fit-the-tab-never-bigger"
    )]
    #[test]
    fn a_gif_holds_still_on_its_first_frame() {
        let frame = |colour| {
            let pixels = RgbaImage::from_pixel(4, 3, Rgba(colour));
            image::Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(100, 1))
        };
        let mut gif = Vec::new();
        GifEncoder::new(&mut gif).encode_frames([frame([200, 30, 30, 255]), frame([30, 30, 200, 255])]).unwrap();

        let image = FileImage::read(MediaType::Gif, &gif, 0).unwrap();

        assert_eq!(image.picture().frame_count(), 1);
        assert_eq!((image.width, image.height), (4, 3));
        let [red, _, blue, _] = image.pixels().unwrap().get_pixel(0, 0).0;
        assert!(red > blue, "the first frame, which is red: {red} and {blue}");
    }

    #[spec_link::spec(
        "files/images-and-videos.md",
        "an-svg-drawing-shows-as-its-picture-as-an-image-does-at-the-size-it-says-it-is"
    )]
    #[test]
    fn a_drawing_is_drawn_at_twice_the_size_it_says() {
        let svg =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="4" height="4"/></svg>"#;

        let drawing = FileImage::drawn(svg, 0, SvgRenderer::new(Arc::new(()))).unwrap();

        assert_eq!((drawing.width, drawing.height), (40, 30), "the size it says");
        let drawn = drawing.picture().size(0);
        assert_eq!((drawn.width.0, drawn.height.0), (80, 60), "drawn at twice that");
    }
}
