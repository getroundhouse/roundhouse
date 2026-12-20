//! Named by what each is for rather than by its value, so a second theme would be a second set of values for the same
//! names.

#[cfg(test)]
mod tests;

mod contrast;
mod made;
#[cfg(any(test, feature = "testing"))]
mod named;
mod oklab;
mod palette;
mod ramp;
mod srgb;
mod strength;
mod tint;

pub(crate) use contrast::lc;
#[cfg(any(test, feature = "testing"))]
pub use named::{Grey, NamedColor};
#[cfg(test)]
use palette::hsla;
pub use palette::{Color, Colors, colors};
pub use strength::Strength;
pub use tint::Tint;
