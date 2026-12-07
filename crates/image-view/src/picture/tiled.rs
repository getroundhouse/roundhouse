//! GPUI draws an image from one texture, and a GPU's textures are only so big: 16,384 pixels a side on a Mac, and fewer
//! on some machines. So an image is kept as tiles that any texture holds, and drawn from only those in sight.
//!
//! It's kept at each halving of its size too. Drawn small from its own pixels, a big image would need every tile on
//! the GPU, which draws each pixel of the screen from a few of the image's and skips the rest.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{App, RenderImage, Window};
use image::{DynamicImage, Frame, RgbaImage, imageops};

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
            // Each pixel is the average of the four it's made from, so nothing a level shows is skipped.
            level = level.thumbnail_exact(width.div_ceil(2), height.div_ceil(2));
        }
        Tiled(levels.into())
    }

    /// One GPUI already holds decoded, such as one drawn in a reply, cut as [`Self::cut`] cuts an image. `None` if it
    /// has no picture. Takes a while for a big one, so it's for a background thread.
    pub fn cut_drawn(picture: &RenderImage) -> Option<Tiled> {
        let drawn = picture.size(0);
        let (width, height) = (u32::try_from(drawn.width.0).ok()?, u32::try_from(drawn.height.0).ok()?);
        let mut pixels = RgbaImage::from_raw(width, height, picture.as_bytes(0)?.to_vec())?;
        swap_red_and_blue(&mut pixels);
        Some(Tiled::cut(pixels.into()))
    }

    /// One that's drawn whole, as it is: one the renderer made, such as an SVG's, or one that fits what GPUI draws as
    /// one picture. One with several frames plays.
    pub fn whole(picture: Arc<RenderImage>) -> Tiled {
        let drawn = picture.size(0);
        let (width, height) = (u32::try_from(drawn.width.0), u32::try_from(drawn.height.0));
        let tile = Tile { left: 0, top: 0, picture, on_gpu: AtomicBool::new(false) };
        Tiled(
            [Level { width: width.unwrap_or_default(), height: height.unwrap_or_default(), tiles: vec![tile] }].into(),
        )
    }

    /// Its pixels at its own size, in GPUI's order of channels. Copying a big one takes a while, so it's for a
    /// background thread.
    pub fn pixels(&self) -> Option<RgbaImage> {
        let level = self.0.first()?;
        let mut pixels = RgbaImage::new(level.width, level.height);
        for tile in &level.tiles {
            let size = tile.picture.size(0);
            let (width, height) = (u32::try_from(size.width.0).ok()?, u32::try_from(size.height.0).ok()?);
            let part = RgbaImage::from_raw(width, height, tile.picture.as_bytes(0)?.to_vec())?;
            imageops::replace(&mut pixels, &part, tile.left.into(), tile.top.into());
        }
        Some(pixels)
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
        let starts = |side: u32| (0..side).step_by(TILE as usize);
        let tiles = starts(height)
            .flat_map(|top| starts(width).map(move |left| (left, top)))
            .map(|(left, top)| {
                let mut pixels = image.crop_imm(left, top, TILE.min(width - left), TILE.min(height - top)).into_rgba8();
                swap_red_and_blue(&mut pixels);
                let picture = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
                Tile { left, top, picture, on_gpu: AtomicBool::new(false) }
            })
            .collect();
        Level { width, height, tiles }
    }
}

/// GPUI draws what it's given as blue, green, red and alpha, and an image is read as red, green, blue and alpha.
pub fn swap_red_and_blue(pixels: &mut RgbaImage) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}
