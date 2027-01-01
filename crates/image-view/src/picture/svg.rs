//! A drawing keeps its paths and a first picture. Each place that draws it can ask for more detail independently,
//! so opening a drawing leaves the column's picture alone.

use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Bounds, Context, Corners, DevicePixels, ElementId, ParsedSvg, Pixels, Point, RenderImage,
    Size, SvgRenderer, SvgSize, Task, Window, px,
};
use image::RgbaImage;
use look::pixels;

use super::decoding::ONE_PICTURE;
use super::frames::first_frame;
use super::parsing::{SafeSvg, safe};
use super::reading::TileOrigin;
use super::size::PixelSize;
use super::tiled::swap_red_and_blue;

#[derive(Clone)]
pub struct Drawing {
    paths: Arc<ParsedSvg>,
    renderer: SvgRenderer,
    preview: Arc<RenderImage>,
    size: PixelSize,
    pub(super) ground: Ground,
}

#[derive(Clone, Copy)]
pub enum Ground {
    Transparent,
    Pane,
}

impl Drawing {
    /// Leaves out images named by path or URL before GPUI reads the SVG. Resolving its fonts and drawing the
    /// preview takes a while, so call on a background thread.
    pub fn parse(bytes: &[u8], ground: Ground, renderer: SvgRenderer) -> Option<Self> {
        // The preview stays in memory with the text. Bound its longest side, leaving room for a column on a 2× screen.
        const PREVIEW: f32 = 2048.0;
        let SafeSvg { svg, size } = safe(bytes)?;
        let paths = renderer.parse_svg(&svg).ok()?;
        let scale = PREVIEW / pixels(size.longest_side());
        let resolution = if scale >= gpui_kit::SMOOTH_SVG_SCALE_FACTOR {
            SvgSize::ScaleFactor(1.0)
        } else {
            // A long, thin drawing still needs one pixel across its short side.
            let extent = Size::new(px(pixels(size.width)), px(pixels(size.height)));
            SvgSize::ExactSize(extent.to_device_pixels(scale).map(|length| length.max(DevicePixels(1))))
        };
        let preview = renderer.render_parsed(&paths, resolution).ok()?;
        Some(Self { paths: Arc::new(paths), renderer, preview, size, ground })
    }

    /// A server's small vector mark at its final resolution. As with `parse`, call on a background thread.
    pub fn icon(bytes: &[u8], edge: DevicePixels, renderer: &SvgRenderer) -> Option<Arc<RenderImage>> {
        let SafeSvg { svg, size } = super::parsing::icon(bytes)?;
        let paths = renderer.parse_svg(&svg).ok()?;
        let extent = Size::new(px(pixels(size.width)), px(pixels(size.height)));
        let scale = pixels(edge.0.try_into().ok()?) / pixels(size.longest_side());
        let resolution = extent.to_device_pixels(scale).map(|length| length.max(DevicePixels(1)));
        renderer.render_parsed(&paths, SvgSize::ExactSize(resolution)).ok()
    }

    /// The size declared by the SVG, independent of the preview's resolution.
    pub fn size(&self) -> PixelSize {
        self.size
    }

    /// Also used where the Markdown renderer can only take an image.
    pub fn preview(&self) -> &Arc<RenderImage> {
        &self.preview
    }

    /// Twice the size it says, as sharp as a 2× screen draws it, or as much of that as fits one picture.
    pub(super) fn pixels(&self) -> Option<RgbaImage> {
        let scale = (pixels(ONE_PICTURE) / pixels(self.size.longest_side())).min(gpui_kit::SMOOTH_SVG_SCALE_FACTOR);
        let extent = Size::new(px(pixels(self.size.width)), px(pixels(self.size.height)));
        let resolution = extent.to_device_pixels(scale).map(|length| length.max(DevicePixels(1)));
        let drawn = self.renderer.render_parsed(&self.paths, SvgSize::ExactSize(resolution)).ok()?;
        let mut pixels = first_frame(&drawn)?;
        swap_red_and_blue(&mut pixels);
        Some(pixels)
    }

    /// The same transform for every tile, including a partial tile at the right or bottom.
    pub(super) fn tile(&self, origin: TileOrigin) -> Option<Arc<RenderImage>> {
        let device = |length| i32::try_from(length).ok().map(DevicePixels);
        let size = |size: PixelSize| Some(Size::new(device(size.width)?, device(size.height)?));
        let bounds =
            Bounds::new(Point::new(device(origin.left)?, device(origin.top)?), size(origin.extent(self.size))?);
        Region { full_size: size(self.size)?, bounds }.render(self)
    }

    pub(super) fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let scale = window.scale_factor();
        let whole = bounds.to_device_pixels(scale);
        let visible = whole.intersect(&window.content_mask().bounds.to_device_pixels(scale));
        if visible.is_empty() {
            return;
        }
        let mut picture = self.preview.clone();
        let mut place = bounds;
        let preview = picture.size(0);
        // Between a pixel and two per screen pixel, the preview already has the detail and downsamples cleanly.
        let fits = |side: DevicePixels, drawn: DevicePixels| side <= drawn && side.0 >= drawn.0 / 2;
        if !fits(whole.size.width, preview.width) || !fits(whole.size.height, preview.height) {
            let key = ElementId::named_usize("drawing", self.preview.id.0);
            let cache = window.use_keyed_state(key, cx, |_, cx| Raster::new(cx));
            let area = Region { full_size: whole.size, bounds: visible - whole.origin };
            if let Some((part, drawn)) = cache.update(cx, |cache, cx| cache.picture(self, area, cx)) {
                picture = drawn;
                place = (part + whole.origin).to_pixels(scale);
            }
        }
        let _ = window.paint_image(place, place, Corners::default(), picture, 0, false);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Region {
    full_size: Size<DevicePixels>,
    bounds: Bounds<DevicePixels>,
}

impl Region {
    fn covers(self, visible: Self) -> bool {
        self.full_size == visible.full_size && self.bounds.intersect(&visible.bounds) == visible.bounds
    }

    /// Draw a little past the window so a small pan needs no new picture.
    fn padded(self) -> Self {
        const EXTRA: DevicePixels = DevicePixels(256);
        let whole = Bounds::new(Point::default(), self.full_size);
        Self { bounds: self.bounds.dilate(EXTRA).intersect(&whole), ..self }
    }

    fn render(self, drawing: &Drawing) -> Option<Arc<RenderImage>> {
        let size = SvgSize::Region { full_size: self.full_size, bounds: self.bounds };
        drawing.renderer.render_parsed(&drawing.paths, size).ok()
    }
}

/// One render in flight per visible copy of the drawing. A pinch can pass through many sizes while it runs.
#[derive(Default)]
struct Raster {
    wanted: Option<Region>,
    finished: Option<(Region, Option<Arc<RenderImage>>)>,
    running: Option<Task<()>>,
}

impl Raster {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(Self::release).detach();
        Self::default()
    }

    fn release(&mut self, cx: &mut App) {
        if let Some((_, Some(picture))) = self.finished.take() {
            cx.defer(move |cx| cx.drop_image(picture, None));
        }
    }

    fn picture(
        &mut self,
        drawing: &Drawing,
        visible: Region,
        cx: &mut Context<Self>,
    ) -> Option<(Bounds<DevicePixels>, Arc<RenderImage>)> {
        self.wanted = Some(visible);
        if let Some((part, picture)) = &self.finished
            && part.covers(visible)
        {
            return picture.clone().map(|picture| (part.bounds, picture));
        }
        if self.running.is_none() {
            let (part, drawing) = (visible.padded(), drawing.clone());
            self.running = Some(cx.spawn(async move |this, cx| {
                let picture = cx.background_spawn(async move { part.render(&drawing) }).await;
                let _ = this.update(cx, |cache, cx| {
                    cache.running = None;
                    if cache.wanted.is_some_and(|wanted| part.covers(wanted)) {
                        cache.release(cx);
                        cache.finished = Some((part, picture));
                    }
                    cx.notify();
                });
            }));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, point, size};

    use super::*;

    fn region(left: i32) -> Region {
        let full_size = size(DevicePixels(16_000), DevicePixels(800));
        let bounds =
            Bounds::new(point(DevicePixels(left), DevicePixels(400)), size(DevicePixels(100), DevicePixels(40)));
        Region { full_size, bounds }
    }

    #[gpui_kit::test]
    fn a_long_thin_drawing_still_has_a_preview(cx: &mut TestAppContext) {
        let renderer = cx.update(|cx| cx.svg_renderer());
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="6000" height="1">
            <rect width="6000" height="1"/></svg>"#;
        let drawing = Drawing::parse(svg, Ground::Transparent, renderer).unwrap();

        assert_eq!(drawing.preview().size(0).height, DevicePixels(1));
    }

    #[gpui_kit::test]
    fn zooming_a_wide_drawing_resolves_a_line_one_screen_pixel_wide_and_keeps_it_through_a_small_pan(
        cx: &mut TestAppContext,
    ) {
        let renderer = cx.update(|cx| cx.svg_renderer());
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2000" height="100">
            <rect x="1500" y="50" width="0.125" height="1" fill="red"/></svg>"#;
        let drawing = Drawing::parse(svg, Ground::Transparent, renderer).unwrap();
        let cache = cx.new(Raster::new);
        let picture =
            |cx: &mut TestAppContext, left| cache.update(cx, |cache, cx| cache.picture(&drawing, region(left), cx));

        assert!(picture(cx, 11_950).is_none());
        cx.run_until_parked();

        let (part, drawn) = picture(cx, 11_950).unwrap();
        assert_eq!(drawn.size(0), part.size);
        let at = |x: i32| {
            let row = (400 - part.origin.y.0) * part.size.width.0;
            let start = usize::try_from(row + x - part.origin.x.0).unwrap() * 4;
            &drawn.as_bytes(0).unwrap()[start..start + 4]
        };
        assert_eq!(at(11_999), [0; 4]);
        assert_eq!(at(12_000), [0, 0, 255, 255], "one opaque red pixel in GPUI's channel order");
        assert_eq!(at(12_001), [0; 4]);
        assert_eq!(picture(cx, 11_960).unwrap().1.id, drawn.id);
        assert!(picture(cx, 1000).is_none());
        assert!(picture(cx, 2000).is_none());
        cx.run_until_parked();
        assert!(picture(cx, 2000).is_none(), "the first pan finished after the second");
        cx.run_until_parked();
        assert_ne!(picture(cx, 2000).unwrap().1.id, drawn.id);
    }
}
