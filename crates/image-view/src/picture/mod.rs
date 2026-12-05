pub use drawing::{Placed, edged, fitted, fitted_over, on_checkerboard};
pub use tiled::{Tiled, swap_red_and_blue};

mod drawing;
#[cfg(test)]
mod tests;
mod tiled;
