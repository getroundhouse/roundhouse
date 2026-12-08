pub use decoding::{decoded, fits_one_picture, one_picture};
pub use drawing::{Placed, edged, fitted, fitted_over, on_checkerboard};
pub use size::{PixelSize, fit};
pub use tiled::{Tiled, swap_red_and_blue};

mod decoding;
mod drawing;
mod frames;
mod size;
#[cfg(test)]
mod tests;
mod tiled;
