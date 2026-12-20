//! Reads matching tiles at the images' own sizes. Two pictures can cover different amounts of the last tile.

use image::RgbaImage;

use super::drawing::Picture;
use super::frames::first_frame;
use super::size::PixelSize;
use super::tiled::{TILE, swap_red_and_blue};

/// The top left of a tile in the grid shared by all pictures.
#[derive(Clone, Copy)]
pub struct TileOrigin {
    pub(super) left: u32,
    pub(super) top: u32,
}

impl PixelSize {
    pub fn tiles(self) -> impl Iterator<Item = TileOrigin> {
        let starts = |side: u32| (0..side).step_by(TILE as usize);
        starts(self.height).flat_map(move |top| starts(self.width).map(move |left| TileOrigin { left, top }))
    }
}

impl TileOrigin {
    pub const SIDE: u32 = TILE;

    pub fn position(self) -> (u32, u32) {
        (self.left, self.top)
    }

    pub fn inside(self, size: PixelSize) -> bool {
        self.left < size.width && self.top < size.height
    }

    pub(super) fn extent(self, size: PixelSize) -> PixelSize {
        PixelSize::new(TILE.min(size.width - self.left), TILE.min(size.height - self.top))
    }
}

impl Picture {
    /// Red first, empty outside the picture, or `None` if the tile couldn't be drawn. For a background thread.
    pub fn tile(&self, origin: TileOrigin) -> Option<RgbaImage> {
        let mut pixels = match self {
            Self::Tiles(tiles) => tiles.tile(origin)?,
            Self::Drawing(drawing) => {
                if !origin.inside(drawing.size()) {
                    return Some(RgbaImage::default());
                }
                first_frame(drawing.tile(origin)?.as_ref())?
            }
        };
        swap_red_and_blue(&mut pixels);
        Some(pixels)
    }
}
