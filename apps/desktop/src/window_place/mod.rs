//! It belongs to this computer, as a setting does, but nobody chooses it in Settings, so it has its own file,
//! `window.json`.

#[cfg(test)]
use client_core::this_device::write_json;
#[cfg(test)]
use gpui_kit::{Bounds, DisplayId, Pixels, WindowBounds, point, px, size};

mod system;
#[cfg(test)]
mod tests;

mod placement;
pub use placement::Opens;
#[cfg(any(test, feature = "testing"))]
pub(crate) use placement::SETTLES_AFTER;
#[cfg(test)]
use placement::{Attached, DisplayUuid, FILE, Mode, Place, read};
pub(crate) use placement::{MIN_WIDTH, follow, last_look, minimum_size, open_at};
