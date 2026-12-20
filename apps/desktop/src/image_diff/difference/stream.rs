//! The count, outlines and stripes use the original pixel grid. Only the faded picture, which the diff always
//! fits to the pane, can be smaller. Each worker holds one pair of input tiles at a time.

use std::cell::RefCell;
use std::thread;

use image::{Rgba, RgbaImage, imageops};
use image_view::{Picture, PixelSize, TileOrigin, Tiled};
use parking_lot::Mutex;

use super::pixels::{CELL, Changes, Difference, Place, joined, uncovered};
use crate::file_image::FileImage;

/// Up to 64 MiB of RGBA before tiling and making the smaller copies. A wide, short image can still fit at 100%.
const PREVIEW_PIXELS: u64 = 4096 * 4096;

/// Allow a worker for each full tile's worth of pixels in the larger input. A thin strip can span many
/// tiles with little to compare. Four workers keep the extra tile buffers bounded even on a many-core machine.
fn workers([before, after]: [PixelSize; 2], available: usize) -> usize {
    let area = |size: PixelSize| u64::from(size.width) * u64::from(size.height);
    let full = area(before).max(area(after)) / u64::from(TileOrigin::SIDE).pow(2);
    usize::try_from(full.clamp(1, 4)).unwrap_or(1).min(available)
}

impl Difference {
    /// For a background thread. Stops between tiles when the view no longer wants this comparison.
    pub(crate) fn between(
        before: &FileImage,
        after: &FileImage,
        colour: Rgba<u8>,
        wanted: impl FnMut() -> bool + Send,
    ) -> Option<Self> {
        let sizes = [before.size, after.size];
        let size = PixelSize::new(before.size.width.max(after.size.width), before.size.height.max(after.size.height));
        let preview = Preview::new(size, PREVIEW_PIXELS)?;
        let step = preview.step;
        // A tall image beside a wide one can leave most of their shared frame empty.
        let extra = after.size.tiles().filter(|origin| !origin.inside(before.size));
        let origins = before.size.tiles().chain(extra);
        let work = Mutex::new(Work { origins, wanted, stopped: false, preview, changed: 0, places: Vec::new() });
        let (before, after) = (before.picture(), after.picture());
        let compare = || loop {
            let Some(origin) = work.lock().next() else { return };
            let Some(tile) = Tile::compare(&before, &after, origin, colour, step) else {
                work.lock().stopped = true;
                return;
            };
            work.lock().add(origin, tile);
        };
        let count = workers(sizes, thread::available_parallelism().map_or(1, usize::from));
        run(count, compare);
        let mut result = work.into_inner();
        if result.stopped || !(result.wanted)() {
            return None;
        }
        Some(Self {
            picture: Tiled::cut(result.preview.pixels.into()),
            size,
            changed: result.changed,
            // A single change can cross a tile edge or meet another at a corner.
            places: joined(result.places, CELL),
            uncovered: uncovered(sizes),
            drawn: RefCell::new(None),
        })
    }
}

/// The calling thread takes tiles too, including any left if a helper couldn't start.
fn run(count: usize, compare: impl Fn() + Sync) {
    if count == 1 {
        return compare();
    }
    thread::scope(|scope| {
        for _ in 1..count {
            if thread::Builder::new().spawn_scoped(scope, &compare).is_err() {
                break;
            }
        }
        compare();
    });
}

struct Work<I, F> {
    origins: I,
    wanted: F,
    stopped: bool,
    preview: Preview,
    changed: u64,
    places: Vec<Place>,
}

impl<I: Iterator<Item = TileOrigin>, F: FnMut() -> bool> Work<I, F> {
    fn next(&mut self) -> Option<TileOrigin> {
        if self.stopped {
            return None;
        }
        let origin = self.origins.next()?;
        if !(self.wanted)() {
            self.stopped = true;
            return None;
        }
        Some(origin)
    }

    fn add(&mut self, origin: TileOrigin, tile: Tile) {
        self.changed += tile.changed;
        self.places.extend(tile.places);
        self.preview.put(origin, &tile.pixels);
    }
}

struct Tile {
    changed: u64,
    places: Vec<Place>,
    pixels: RgbaImage,
}

impl Tile {
    fn compare(before: &Picture, after: &Picture, origin: TileOrigin, colour: Rgba<u8>, step: u32) -> Option<Self> {
        let (old, new) = (before.tile(origin)?, after.tile(origin)?);
        let changes = Changes::between(&old, &new);
        let count = changes.count();
        let mut places = if count == 0 { Vec::new() } else { changes.places() };
        let (left, top) = origin.position();
        for place in &mut places {
            place.x += left;
            place.y += top;
        }
        let pixels = reduced(changes.picture(&old, &new, colour), step);
        Some(Self { changed: count, places, pixels })
    }
}

fn reduced(tile: RgbaImage, step: u32) -> RgbaImage {
    if step == 1 { tile } else { imageops::thumbnail(&tile, tile.width().div_ceil(step), tile.height().div_ceil(step)) }
}

struct Preview {
    pixels: RgbaImage,
    step: u32,
}

impl Preview {
    fn new(size: PixelSize, limit: u64) -> Option<Self> {
        // A power of two divides the tile side exactly, so adjacent tiles never write the same output pixel.
        let mut step = 1;
        loop {
            let (width, height) = (size.width.div_ceil(step), size.height.div_ceil(step));
            if u64::from(width) * u64::from(height) <= limit {
                return Some(Self { pixels: RgbaImage::new(width, height), step });
            }
            if step == TileOrigin::SIDE {
                return None;
            }
            step *= 2;
        }
    }

    fn put(&mut self, origin: TileOrigin, tile: &RgbaImage) {
        let (left, top) = origin.position();
        imageops::replace(&mut self.pixels, tile, i64::from(left / self.step), i64::from(top / self.step));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_inputs_use_helpers_and_never_more_than_the_machine_can_run() {
        let wide = PixelSize::new(20_000, 4);
        let tall = PixelSize::new(4, 20_000);
        let large = PixelSize::new(20_000, 20_000);

        assert_eq!(workers([wide, tall], 12), 1);
        assert_eq!(workers([PixelSize::new(2048, 1024), wide], 12), 2);
        assert_eq!(workers([wide, large], 12), 4);
        assert_eq!(workers([large, large], 2), 2);
        assert_eq!(workers([large, large], 1), 1);
    }

    #[test]
    fn a_reduced_preview_places_the_partial_tile_right_after_the_whole_one() {
        let width = TileOrigin::SIDE;
        let size = PixelSize::new(width + 3, 4);
        let mut preview = Preview::new(size, u64::from(width + 4)).unwrap();
        let mut tiles = size.tiles();
        let grey = Rgba([100, 100, 100, 255]);
        let yellow = Rgba([230, 190, 60, 255]);
        preview.put(tiles.next().unwrap(), &reduced(RgbaImage::from_pixel(width, 4, grey), preview.step));
        preview.put(tiles.next().unwrap(), &reduced(RgbaImage::from_pixel(3, 4, yellow), preview.step));

        assert_eq!(preview.pixels.dimensions(), (width / 2 + 2, 2));
        for (x, _, pixel) in preview.pixels.enumerate_pixels() {
            assert_eq!(*pixel, if x < width / 2 { grey } else { yellow });
        }
    }
}
