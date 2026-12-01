//! GPUI reads a window's bounds from its placement, which is wrong for one Windows has snapped, stretched, minimized
//! or destroyed. This moves them by how far the window is from its placement, so it goes with the GPUI upgrade that
//! has GPUI read the window's own rect, after which it would move them twice. It's built for the tests everywhere,
//! since unit tests don't run on Windows.

#[cfg(test)]
use gpui_kit::WindowBounds;
#[cfg(test)]
use gpui_kit::{Bounds, Pixels, point, px, size};

#[cfg(test)]
mod tests;

mod bounds;
#[cfg(target_os = "windows")]
pub(super) use bounds::window_bounds;
#[cfg(not(target_os = "windows"))]
pub(super) use bounds::window_bounds;
#[cfg(test)]
use bounds::{Rect, Shown, bounds, in_placement_terms, moved_to};
