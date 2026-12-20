//! No UI and no async runtime, as `docs/principles/layers.md` says.

#![warn(clippy::wildcard_enum_match_arm)]

mod bgra;
#[cfg(feature = "testing")]
pub mod fixtures;
mod iso_media;
mod keyframes;
mod libvpx;
mod parts;
mod picture;
mod player;
mod webm;

pub use bgra::Rows;
pub use iso_media::{About, about};
pub use libvpx::{DecodeError, LibvpxError};
pub use parts::{Fetch, Part, Parts};
pub use picture::{Colors, Matrix, Picture, Plane, Subsampling};
pub use player::{Decoded, Player, Shown};
pub use webm::{Frame, OpenError, ReadError, WebmVideo};
