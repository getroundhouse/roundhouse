//! GPUI draws an image from one texture, and a GPU's textures are only so big: 16,384 pixels a side on a Mac, and fewer
//! on some machines. So an image is kept as tiles that any texture holds, and drawn from only those in sight.
//!
//! It's kept at each halving of its size too. Drawn small from its own pixels, a big image would need every tile on
//! the GPU, which draws each pixel of the screen from a few of the image's and skips the rest.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{App, RenderImage, Window};
use image::{DynamicImage, Frame, ImageBuffer, Pixel, Rgba, RgbaImage};

use super::frames::first_frame;
use super::reading::TileOrigin;
use super::size::PixelSize;

/// The side of the texture every one of GPUI's renderers starts with, so a tile fits whatever the GPU's limit is.
pub(super) const TILE: u32 = 1024;
/// The longest side a level is halved from, so the smallest level is as small as an image is likely to be drawn.
const SMALL_ENOUGH: u32 = 256;

/// Shared by its clones, so the tiles one puts on the GPU are there for the others.
#[derive(Clone)]
pub struct Tiled(Arc<[Level]>);

/// The whole image, at its own size or at a halving of it.
pub(super) struct Level {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) tiles: Vec<Tile>,
}

pub(super) struct Tile {
    pub(super) left: u32,
    pub(super) top: u32,
    /// In GPUI's order of channels.
    pub(super) picture: Arc<RenderImage>,
    /// Whether it's been drawn since it was last let go of, so only those are let go of.
    on_gpu: AtomicBool,
}

impl Tiled {
    /// Takes a while for a big image, so it's for a background thread.
    pub fn cut(image: DynamicImage) -> Tiled {
        let mut levels = Vec::new();
        let mut level = image;
        loop {
            levels.push(Level::cut(&level));
            let (width, height) = (level.width(), level.height());
            if width.max(height) <= SMALL_ENOUGH {
                break;
            }
            level = halved(&level);
        }
        Tiled(levels.into())
    }

    /// One GPUI already holds decoded, such as one drawn in a reply, cut as [`Self::cut`] cuts an image. `None` if it
    /// has no picture. Takes a while for a big one, so it's for a background thread.
    pub fn cut_drawn(picture: &RenderImage) -> Option<Tiled> {
        let mut pixels = first_frame(picture)?;
        swap_red_and_blue(&mut pixels);
        Some(Tiled::cut(pixels.into()))
    }

    /// One that fits in a single texture. One with several frames plays.
    pub fn whole(picture: Arc<RenderImage>) -> Tiled {
        let drawn = picture.size(0);
        let (width, height) = (u32::try_from(drawn.width.0), u32::try_from(drawn.height.0));
        let tile = Tile { left: 0, top: 0, picture, on_gpu: AtomicBool::new(false) };
        Tiled(
            [Level { width: width.unwrap_or_default(), height: height.unwrap_or_default(), tiles: vec![tile] }].into(),
        )
    }

    pub(super) fn tile(&self, origin: TileOrigin) -> Option<RgbaImage> {
        let level = self.0.first()?;
        let size = PixelSize::new(level.width, level.height);
        if !origin.inside(size) {
            return Some(RgbaImage::default());
        }
        // A picture held whole can span several grid tiles. Borrow the frame so we copy only this tile.
        if let [whole] = level.tiles.as_slice()
            && size.longest_side() > TILE
        {
            let pixels = ImageBuffer::<Rgba<u8>, _>::from_raw(level.width, level.height, whole.picture.as_bytes(0)?)?;
            let part = origin.extent(size);
            return Some(RgbaImage::from_fn(part.width, part.height, |x, y| {
                *pixels.get_pixel(origin.left + x, origin.top + y)
            }));
        }
        let index =
            u64::from(origin.top / TILE) * u64::from(level.width.div_ceil(TILE)) + u64::from(origin.left / TILE);
        first_frame(&level.tiles.get(usize::try_from(index).ok()?)?.picture)
    }

    /// The same picture, which releasing one would take from the other.
    pub fn is(&self, other: &Tiled) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Lets GPUI drop every tile once the window being updated, which GPUI leaves out, is back among the rest.
    pub fn release(&self, cx: &mut App) {
        let tiled = self.clone();
        cx.defer(move |cx| {
            for tile in tiled.0.iter().flat_map(|level| &level.tiles) {
                if tile.on_gpu.swap(false, Ordering::Relaxed) {
                    cx.drop_image(tile.picture.clone(), None);
                }
            }
        });
    }

    #[cfg(test)]
    pub(super) fn levels(&self) -> &[Level] {
        &self.0
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn pictures(&self) -> Vec<Arc<RenderImage>> {
        self.0.iter().flat_map(|level| &level.tiles).map(|tile| tile.picture.clone()).collect()
    }

    /// The smallest level with a pixel or more for each of the screen's, across `device_pixels` of it, so the GPU
    /// draws each from at most four of the level's. The image at its own size if it's drawn bigger than that.
    pub(super) fn level_for(&self, device_pixels: (f32, f32)) -> Option<&Level> {
        // Half a pixel's leeway, so a level drawn at its own size isn't passed over for a rounding error.
        let covers = |level: &&Level| {
            look::pixels(level.width) + 0.5 >= device_pixels.0 && look::pixels(level.height) + 0.5 >= device_pixels.1
        };
        self.0.iter().rev().find(covers).or(self.0.first())
    }

    /// Notes that `drawn` of `level` are on the GPU now, and lets go of every other tile that was, so the GPU holds
    /// only what's in sight however big the image is.
    pub(super) fn keep_only(&self, level: &Level, drawn: &[usize], window: &mut Window) {
        for other in self.0.iter() {
            let this_level = std::ptr::eq(other, level);
            for (index, tile) in other.tiles.iter().enumerate() {
                let shown = this_level && drawn.contains(&index);
                if tile.on_gpu.swap(shown, Ordering::Relaxed) && !shown {
                    // Nothing to do if it can't: the tile stays on the GPU until the picture is released.
                    let _ = window.drop_image(tile.picture.clone());
                }
            }
        }
    }
}

impl Level {
    fn cut(image: &DynamicImage) -> Level {
        let (width, height) = (image.width(), image.height());
        let size = PixelSize::new(width, height);
        let tiles = size
            .tiles()
            .map(|origin| {
                let (left, top) = origin.position();
                let pixels = tile_pixels(image, origin, origin.extent(size));
                let picture = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
                Tile { left, top, picture, on_gpu: AtomicBool::new(false) }
            })
            .collect();
        Level { width, height, tiles }
    }
}

fn tile_pixels(image: &DynamicImage, origin: TileOrigin, size: PixelSize) -> RgbaImage {
    if let Some(rgb) = image.as_rgb8() {
        return copy_tile(rgb, origin, size);
    }
    if let Some(rgba) = image.as_rgba8() {
        return copy_tile(rgba, origin, size);
    }
    let mut pixels = image.crop_imm(origin.left, origin.top, size.width, size.height).into_rgba8();
    swap_red_and_blue(&mut pixels);
    pixels
}

/// Write RGB and RGBA straight into GPUI's channel order. Cropping and then converting would copy each tile twice.
fn copy_tile<P: Pixel<Subpixel = u8>>(
    image: &ImageBuffer<P, Vec<u8>>,
    origin: TileOrigin,
    size: PixelSize,
) -> RgbaImage {
    let channels = usize::from(P::CHANNEL_COUNT);
    let stride = image.width() as usize * channels;
    let left = origin.left as usize * channels;
    let width = size.width as usize;
    let rows = image.as_raw()[origin.top as usize * stride..].chunks_exact(stride);
    let mut tile = RgbaImage::new(size.width, size.height);
    for (row, output) in rows.zip(tile.chunks_exact_mut(width * 4)) {
        let input = row[left..left + width * channels].chunks_exact(channels);
        for (pixel, dest) in input.zip(output.as_chunks_mut::<4>().0) {
            *dest = [pixel[2], pixel[1], pixel[0], pixel.get(3).copied().unwrap_or(255)];
        }
    }
    tile
}

fn halved(image: &DynamicImage) -> DynamicImage {
    let (width, height) = (image.width(), image.height());
    // An odd side leaves some output pixels with fewer than four contributors. Let the resampler choose them.
    if width > 0 && height > 0 && width.is_multiple_of(2) && height.is_multiple_of(2) {
        if let Some(rgb) = image.as_rgb8() {
            return average_blocks(rgb).into();
        }
        if let Some(rgba) = image.as_rgba8() {
            return average_blocks(rgba).into();
        }
    }
    image.thumbnail_exact(width.div_ceil(2), height.div_ceil(2))
}

/// Each output pixel covers exactly two adjacent pixels in each of two rows.
fn average_blocks<P: Pixel<Subpixel = u8>>(image: &ImageBuffer<P, Vec<u8>>) -> ImageBuffer<P, Vec<u8>> {
    let channels = usize::from(P::CHANNEL_COUNT);
    let stride = image.width() as usize * channels;
    let mut small = ImageBuffer::<P, Vec<u8>>::new(image.width() / 2, image.height() / 2);
    for (rows, output) in image.chunks_exact(2 * stride).zip(small.chunks_exact_mut(stride / 2)) {
        let (top, bottom) = rows.split_at(stride);
        let blocks = top.chunks_exact(2 * channels).zip(bottom.chunks_exact(2 * channels));
        for ((upper, lower), pixel) in blocks.zip(output.chunks_exact_mut(channels)) {
            for (i, channel) in pixel.iter_mut().enumerate() {
                let pair = |row: &[u8]| u16::from(row[i]) + u16::from(row[i + channels]);
                // Round to the nearest byte, with ties rounded up as in thumbnail_exact.
                *channel = u8::try_from((pair(upper) + pair(lower) + 2) / 4).unwrap_or(255);
            }
        }
    }
    small
}

/// GPUI draws what it's given as blue, green, red and alpha, and an image is read as red, green, blue and alpha.
pub(super) fn swap_red_and_blue(pixels: &mut RgbaImage) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}
