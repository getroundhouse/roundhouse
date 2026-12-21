//! What a host shows beside its text: the numbers in the gutter, tints on lines and on words, and rows between lines
//! that it draws itself. The viewer knows nothing of where they come from, such as a diff.

mod beside;
mod between;
mod level;
mod marks;
mod numbers;

pub use beside::{At, Between, Change, Feed, Height, Rows, Tint};
pub(crate) use between::{Beside, Heights, Spacers};
pub(crate) use marks::{Tints, words};
pub(crate) use numbers::{Covered, Labels};
pub use numbers::{Gutter, Numbers};
