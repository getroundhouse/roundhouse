//! One picture and one view of it for every place that shows an image, so an image of any size draws wherever it's
//! shown, and zooms and moves the same way wherever it's opened. A host decides only where the view goes, and what
//! its bar says beside the zoom.
#![warn(clippy::wildcard_enum_match_arm)]

// GPUI's macros write their paths from `::gpui`, which is the kit until #3562.
extern crate gpui_kit as gpui;

mod keys;
mod picture;
mod view;
mod zoom;

pub use keys::{ZoomIn, ZoomOut, ZoomToActualSize, ZoomToFit, bind_keys};
pub use picture::{
    Drawing, Ground, Picture, PixelSize, Placed, TileOrigin, Tiled, decoded, edged, fit, fits_one_picture, fitted,
    fitted_over, from_rgba, one_picture, system_fonts, thumbnail,
};
pub use view::{IMAGE_ID, ImageView, VIEW_ID, ZOOM_SAID_ID};
