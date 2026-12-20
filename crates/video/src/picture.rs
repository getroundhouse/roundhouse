/// One whose [`Matrix`] is [`Matrix::Identity`] holds green, blue and red in its planes. It borrows the decoder's
/// memory, so it's drawn or copied before the next frame is decoded.
#[derive(Debug)]
pub struct Picture<'a> {
    /// In pixels, as it's shown.
    pub width: usize,
    pub height: usize,
    pub colors: Colors,
    pub subsampling: Subsampling,
    pub y: Plane<'a>,
    pub u: Plane<'a>,
    pub v: Plane<'a>,
}

/// How many pixels share each U and V, as powers of two: 1 and 1 for 4:2:0, 1 and 0 for 4:2:2, 0 and 1 for 4:4:0,
/// and 0 and 0 for 4:4:4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subsampling {
    pub across: u32,
    pub down: u32,
}

impl Subsampling {
    pub const FOUR_FOUR_FOUR: Subsampling = Subsampling { across: 0, down: 0 };
    pub const FOUR_TWO_ZERO: Subsampling = Subsampling { across: 1, down: 1 };

    pub fn chroma_size(self, width: usize, height: usize) -> (usize, usize) {
        (width.div_ceil(1 << self.across), height.div_ceil(1 << self.down))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub matrix: Matrix,
    /// Whether Y, U and V use every value from 0 to 255, rather than the studio's 16 to 235 and 240.
    pub full_range: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
    /// The planes hold green, blue and red themselves, each pixel its own sample, using every value.
    Identity,
}

/// `height` rows of `width` bytes, each `stride` bytes after the last.
#[derive(Debug)]
pub struct Plane<'a> {
    /// From the first byte of the first row to the last byte of the last, which the bytes past `width` in each other
    /// row are part of.
    pub data: &'a [u8],
    pub stride: usize,
    pub width: usize,
    pub height: usize,
}

impl Plane<'_> {
    pub fn rows(&self) -> impl Iterator<Item = &[u8]> {
        (0..self.height).map(|row| self.row(row))
    }

    pub fn row(&self, index: usize) -> &[u8] {
        &self.data[index * self.stride..index * self.stride + self.width]
    }
}
