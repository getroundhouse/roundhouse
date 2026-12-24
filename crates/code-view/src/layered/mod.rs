//! What a host draws between lines, and a control over a line's gutter, drawn over one editor or two side by side,
//! where the editors say their blank rows are. They're drawn beside the editors rather than in them, so the keys
//! typed in them, such as in a comment, never reach the editors.

mod drawers;
mod element;
mod layer;
#[cfg(test)]
mod tests;

pub use drawers::{DrawRows, LineControl, RowSpace};
pub(crate) use element::{Drawn, Layered};
pub(crate) use layer::Layer;
